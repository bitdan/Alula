//! 起真的 `alula-host` 进程走一遍：配对、新建、审批、断线重连、撤销、`SIGTERM` 退出，再启动。
//!
//! 数据全在临时目录里，只听回环地址的随机端口；没有显示服务，`claude` 是假的。命令和服务之间的通道
//! 只有 Unix 上有，所以只在 Unix 上跑。

#![cfg(unix)]

use std::io::{BufRead, BufReader};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Output, Stdio};
use std::time::{Duration, Instant};

use alula_remote::test_support::{Client, Phone, code, text};
use winc_config::Json;

/// 等不到时让测试失败的上限，正常时用不到。
const PATIENCE: Duration = Duration::from_secs(30);

/// 用户问的，日志里不能有。
const QUESTION: &str = "什么也别告诉日志";

/// 一台没有桌面的机器。
struct Machine {
    dir: tempfile::TempDir,
}

impl Machine {
    fn new() -> Self {
        let machine = Self {
            dir: tempfile::tempdir().unwrap(),
        };
        for name in ["home", "config/alula", "bin", "project"] {
            std::fs::create_dir_all(machine.path(name)).unwrap();
        }
        // 问一次、等放行，再答完；放行靠目录里出现文件。
        let gate = machine.path("go");
        let script = format!(
            "#!/bin/sh\n\
             [ \"$1\" = auth ] && exit 1\n\
             echo $$ >> '{pids}'\n\
             echo '{{\"type\":\"system\",\"subtype\":\"init\",\"model\":\"m\",\"session_id\":\"s1\"}}'\n\
             echo '{{\"type\":\"control_request\",\"request_id\":\"r1\",\"request\":{{\"subtype\":\"can_use_tool\",\"tool_name\":\"Bash\",\"input\":{{\"command\":\"ls\"}}}}}}'\n\
             while [ ! -e '{gate}' ]; do sleep 0.05; done\n\
             echo '{{\"type\":\"stream_event\",\"event\":{{\"type\":\"content_block_delta\",\"delta\":{{\"type\":\"text_delta\",\"text\":\"the answer\"}}}}}}'\n\
             echo '{{\"type\":\"result\",\"subtype\":\"success\",\"is_error\":false}}'\n\
             exec sleep 60\n",
            pids = machine.path("pids").display(),
            gate = gate.display(),
        );
        let claude = machine.path("bin/fake-claude");
        std::fs::write(&claude, script).unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o700)).unwrap();
        let config = Json::object([(
            "agent",
            Json::object([("claudePath", Json::String(claude.display().to_string()))]),
        )]);
        for place in ["config/alula", "home/Library/Application Support/alula"] {
            std::fs::create_dir_all(machine.path(place)).unwrap();
            std::fs::write(machine.path(place).join("config.json"), config.compact()).unwrap();
        }
        machine
    }

    fn path(&self, name: &str) -> PathBuf {
        self.dir.path().join(name)
    }

    /// 真的程序，只看得到这台机器的目录。
    fn command(&self, args: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_alula-host"));
        command.args(args).stdin(Stdio::null()).env_clear();
        command
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .env("LC_ALL", "C")
            .env("SHELL", "/bin/sh")
            .env("HOME", self.path("home"))
            .env("XDG_CONFIG_HOME", self.path("config"))
            .env("XDG_STATE_HOME", self.path("state"))
            .env("XDG_CACHE_HOME", self.path("cache"))
            .env("CLAUDE_CONFIG_DIR", self.path("claude-home"))
            .env("CODEX_HOME", self.path("codex-home"));
        command
    }

    fn ask(&self, args: &[&str]) -> Output {
        self.command(args).output().unwrap()
    }

    /// 启动服务，等到能用。
    fn serve(&self, port: &str) -> Running {
        let log = (std::fs::OpenOptions::new().create(true).append(true))
            .open(self.path("log"))
            .unwrap();
        let child = (self.command(&["run", "--loopback", "--port", port]))
            .stderr(log)
            .spawn()
            .unwrap();
        let mut running = Running(child);
        let since = Instant::now();
        while !self.ask(&["devices"]).status.success() {
            let ended = running.0.try_wait().unwrap();
            assert!(ended.is_none(), "没有启动：{}", self.log());
            assert!(since.elapsed() < PATIENCE, "没有启动：{}", self.log());
            std::thread::sleep(Duration::from_millis(50));
        }
        running
    }

    fn log(&self) -> String {
        std::fs::read_to_string(self.path("log")).unwrap_or_default()
    }

    fn devices(&self) -> String {
        let out = self.ask(&["devices"]);
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    }

    /// 用 `pair` 显示的链接配上一台手机。
    fn pair(&self, access: &str) -> Paired {
        let mut asking = Running(
            (self.command(&["pair", "--access", access]))
                .stdout(Stdio::piped())
                .spawn()
                .unwrap(),
        );
        let mut lines = BufReader::new(asking.0.stdout.take().unwrap()).lines();
        let mut next = |wanted: &dyn Fn(&str) -> bool| {
            (lines.by_ref().map(Result::unwrap).find(|line| wanted(line))).expect("有这一行")
        };
        assert!(next(&|line| line.contains('█')).contains('█'), "有二维码");
        let link = next(&|line| line.contains("://"));
        let address = next(&|line| line.contains("127.0.0.1:"));
        let port = address.rsplit(':').next().unwrap().trim().parse().unwrap();
        let (phone, client, hello) = Phone::pair(port, &link);
        assert_eq!(text(&hello, "access"), access);
        assert!(asking.wait().success(), "配上以后命令自己结束");
        let mut parts = link.trim().split(['?', '&']);
        let secret = parts.find_map(|part| part.strip_prefix("s=")).unwrap();
        let secret = secret.to_owned();
        assert!(secret.len() > 10);
        Paired {
            phone,
            client,
            port,
            secret,
        }
    }

    /// 服务启动过的假 `claude`。
    fn agents(&self) -> Vec<String> {
        let pids = std::fs::read_to_string(self.path("pids")).unwrap_or_default();
        pids.lines().map(str::to_owned).collect()
    }
}

struct Paired {
    phone: Phone,
    client: Client,
    port: u16,
    secret: String,
}

/// 测试启动的进程，没等到结束时终止它。
struct Running(Child);

impl Running {
    fn wait(&mut self) -> ExitStatus {
        let since = Instant::now();
        loop {
            if let Some(status) = self.0.try_wait().unwrap() {
                return status;
            }
            assert!(since.elapsed() < PATIENCE, "没有结束");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn terminate(&mut self) -> ExitStatus {
        assert!(kill("-TERM", &self.0.id().to_string()));
        self.wait()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// 给进程 `pid` 发信号 `signal`，返回它在不在。
fn kill(signal: &str, pid: &str) -> bool {
    let mut command = Command::new("kill");
    let done = command.args([signal, pid]).stderr(Stdio::null()).status();
    done.unwrap().success()
}

fn list<'a>(json: &'a Json, key: &str) -> &'a [Json] {
    (json.get(key).and_then(Json::as_array)).unwrap_or_default()
}

fn start(project: &Path, rest: &str) -> String {
    let project = Json::String(project.display().to_string()).compact();
    format!(
        r#"{{"project":{project},"agent":"claude","mode":"default","text":"{QUESTION}"{rest}}}"#
    )
}

/// 等到会话 `id` 的卡片。
fn next_card(client: &mut Client, id: &str) -> Json {
    loop {
        let data = client.event("sessions");
        let session = (list(&data, "changed").iter()).find(|s| text(s, "id") == id);
        if let Some([card]) = session.map(|s| list(s, "cards")) {
            return card.clone();
        }
    }
}

#[test]
fn a_phone_goes_all_the_way_with_the_real_program() {
    let machine = Machine::new();
    let refused = machine.ask(&["devices"]);
    assert!(!refused.status.success(), "服务没有运行");
    let mut service = machine.serve("0");

    // 同一份数据只许一个程序用，后来的说明原因并退出。
    let second = machine.ask(&["run", "--loopback", "--port", "0"]);
    assert!(!second.status.success());
    let why = String::from_utf8(second.stderr).unwrap();
    assert!(why.contains("Quit the other one"), "{why}");

    // 配对，新建，审批。
    let Paired {
        phone,
        mut client,
        secret,
        ..
    } = machine.pair("operate");
    assert!(machine.devices().contains("测试手机"));
    let asked = client.ok("session.start", &start(&machine.path("project"), ""));
    let id = text(&asked, "session").to_owned();
    let card = text(&next_card(&mut client, &id), "id").to_owned();
    let answer = format!(r#"{{"session":"{id}","card":"{card}","answer":{{"decision":"allow"}}}}"#);
    client.ok("card.answer", &answer);
    assert_eq!(client.err("card.answer", &answer), "already_handled");

    // 断网期间任务接着做，连上以后看得到结果。
    client.drop_line();
    std::fs::write(machine.path("go"), "").unwrap();
    let mut client = phone.dial();
    client.hello();
    let since = Instant::now();
    let open = format!(r#"{{"session":"{id}"}}"#);
    while !(list(&client.ok("session.open", &open), "entries").iter())
        .any(|entry| text(entry, "text") == "the answer")
    {
        assert!(since.elapsed() < PATIENCE, "没有答完");
        std::thread::sleep(Duration::from_millis(50));
    }

    // 准备命令没同意过，先在手机上问；拒绝就什么都不留下。
    let repo = machine.path("repo");
    std::fs::create_dir_all(repo.join(".winc")).unwrap();
    let setup = r#"{"configurations":[{"name":"agent-setup","command":"touch ran"}]}"#;
    std::fs::write(repo.join(".winc/run.json"), setup).unwrap();
    for args in [
        &["init", "-q"][..],
        &["add", "."],
        &[
            "-c",
            "user.name=T",
            "-c",
            "user.email=t@example.com",
            "commit",
            "-qm",
            "x",
        ],
    ] {
        let git = Command::new("git").current_dir(&repo).args(args).status();
        assert!(git.unwrap().success());
    }
    let tree = start(&repo, r#","worktree":true"#);
    let ask = |client: &mut Client| {
        let id = text(&client.ok("session.start", &tree), "session").to_owned();
        let card = next_card(client, &id);
        assert_eq!(text(&card, "kind"), "setup");
        assert_eq!(text(&card, "command"), "touch ran");
        (id, text(&card, "id").to_owned())
    };
    let decide = |(id, card): &(String, String), decision: &str| {
        format!(r#"{{"session":"{id}","card":"{card}","answer":{{"decision":"{decision}"}}}}"#)
    };
    let trees = || {
        let list = Command::new("git")
            .current_dir(&repo)
            .args(["worktree", "list"])
            .output();
        String::from_utf8(list.unwrap().stdout)
            .unwrap()
            .lines()
            .count()
    };
    let asked = ask(&mut client);
    client.ok("card.answer", &decide(&asked, "deny"));
    assert_eq!(trees(), 1);

    // 同意以后在新工作树里运行，再启动 Agent。
    let asked = ask(&mut client);
    client.ok("card.answer", &decide(&asked, "allow"));
    let since = Instant::now();
    while machine.agents().len() < 2 {
        assert!(since.elapsed() < PATIENCE, "没有启动：{}", machine.log());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(trees(), 2);
    assert!(!repo.join("ran").exists(), "不在主工作树里运行");
    // 同意记下来了，再新建不问。
    let state = machine.path("state/alula/state.json");
    assert!(
        std::fs::read_to_string(state)
            .unwrap()
            .contains("agent-setup")
    );

    // 撤销以后马上断开，不能再连。
    let unknown = machine.ask(&["revoke", "没有这台"]);
    assert!(!unknown.status.success());
    assert!(machine.ask(&["revoke", "测试手机"]).status.success());
    assert_eq!(client.bye(), "revoked");
    let hello = phone.dial().ask("hello", r#"{"protocol":1,"app":"test"}"#);
    assert_eq!(code(&hello.unwrap()), "not_paired");
    assert!(!machine.devices().contains("测试手机"));

    // 不配了，链接就作废。
    let mut asking = Running(
        (machine.command(&["pair"]))
            .stdout(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut first = String::new();
    let mut out = BufReader::new(asking.0.stdout.take().unwrap());
    out.read_line(&mut first).unwrap();
    assert!(!asking.terminate().success());

    // 退出时先告诉设备，再结束 Agent。
    let mut last = machine.pair("read");
    assert_eq!(last.client.err("session.start", &tree), "forbidden");
    let agents = machine.agents();
    assert_eq!(agents.len(), 2);
    assert!(kill("-0", &agents[0]), "还在运行");
    assert!(service.terminate().success());
    assert_eq!(last.client.bye(), "quit");
    let since = Instant::now();
    while kill("-0", &agents[0]) {
        assert!(since.elapsed() < PATIENCE, "Agent 没有结束");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(!machine.ask(&["devices"]).status.success());

    // 再启动：配过的设备不用重新配对，旧会话能接着问。
    let mut service = machine.serve(&last.port.to_string());
    let state = machine.ask(&["status"]);
    let state = String::from_utf8(state.stdout).unwrap();
    assert!(state.contains(&format!("port {}", last.port)), "{state}");
    assert!(
        state.contains("Claude: installed but not signed in"),
        "{state}"
    );
    assert!(state.contains("auth login"), "{state}");
    assert_eq!(machine.agents().len(), 2, "只检查，不启动");
    let mut client = last.phone.dial();
    let known = client.hello();
    let sessions = list(&known, "sessions");
    assert_eq!(sessions.len(), 1, "{known:?}");
    let old = text(&sessions[0], "id").to_owned();
    let more = format!(r#"{{"session":"{old}","text":"接着问","when":"queue"}}"#);
    assert_eq!(client.err("message.send", &more), "forbidden");

    // 改权限马上生效，不用重连。
    let access = |to: &str| machine.ask(&["access", "测试手机", to]).status.success();
    assert!(access("operate"));
    client.ok("message.send", &more);
    let since = Instant::now();
    while machine.agents().len() < 3 {
        assert!(since.elapsed() < PATIENCE, "没有接着问：{}", machine.log());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(access("read"));
    assert_eq!(client.err("message.send", &more), "forbidden");
    assert!(service.terminate().success());

    let log = machine.log();
    assert!(log.contains("Connected to"), "{log}");
    for hidden in [
        QUESTION,
        "接着问",
        "the answer",
        "://",
        &secret,
        &last.secret,
    ] {
        assert!(!log.contains(hidden), "日志里不该有：{hidden}");
    }
}
