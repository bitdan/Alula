use super::*;

fn request(site: &Site, method: &str, path: &str, headers: &str) -> String {
    let mut stream = TcpStream::connect(site.addr).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {}\r\n{headers}\r\n",
        site.addr
    )
    .unwrap();
    let mut response = String::new();
    stream.read_to_string(&mut response).unwrap();
    response
}

#[test]
fn nested_page_assets_refresh_and_shutdown() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path();
    fs::create_dir(root.join("docs")).unwrap();
    let page = root.join("docs/设计 #100%.HTML");
    fs::write(&page, "first").unwrap();
    fs::write(root.join("app.css"), "body{}").unwrap();
    let (site, raw) = Site::open(root, &page).unwrap();
    assert!(site.owns(&raw));
    assert!(!site.owns("http://localhost:5173/"));
    let url = crate::local_url(&raw).unwrap();
    assert_eq!(url.host_str(), Some("127.0.0.1"));
    assert!(url.path().ends_with("%20%23100%25.HTML"));
    let response = request(&site, "GET", url.path(), "Sec-Fetch-Site: none\r\n");
    assert!(response.contains("Content-Type: text/html") && response.ends_with("first"));
    let css = url.join("../app.css?v=1").unwrap();
    let response = request(
        &site,
        "GET",
        &css[url::Position::BeforePath..],
        "Sec-Fetch-Site: same-origin\r\n",
    );
    assert!(response.contains("Content-Type: text/css") && response.ends_with("body{}"));
    fs::write(&page, "second").unwrap();
    assert!(request(&site, "GET", url.path(), "").ends_with("second"));
    let head = request(&site, "HEAD", url.path(), "");
    assert!(head.contains("Content-Length: 6") && head.ends_with("\r\n\r\n"));
    let addr = site.addr;
    drop(site);
    assert!(TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_err());
}

#[test]
fn rejects_outside_files_hidden_paths_and_untrusted_requests() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    fs::create_dir_all(root.join(".git")).unwrap();
    for path in [
        "index.htm",
        "../outside.html",
        ".git/private.js",
        ".env",
        ".env.html",
        "secret.pem",
        "app.js",
    ] {
        fs::write(root.join(path), "private").unwrap();
    }
    for path in ["../outside.html", ".env.html", "app.js"] {
        assert!(Site::open(&root, &root.join(path)).is_err());
    }
    let (site, _) = Site::open(&root, &root.join("index.htm")).unwrap();
    for path in [
        "/",
        "/../outside.html",
        "/%2e%2e/outside.html",
        "/..%5coutside.html",
        "/%2Foutside.html",
        "/.env",
        "/%2egit/private.js",
        "/.env.html",
        "/secret.pem",
        "/index.htm:foo.js",
        "//index.htm",
    ] {
        assert!(
            request(&site, "GET", path, "").starts_with("HTTP/1.1 404"),
            "{path}"
        );
    }
    for (method, headers) in [
        ("POST", ""),
        ("GET", "Host: example.org\r\n"),
        ("GET", "Sec-Fetch-Site: cross-site\r\n"),
    ] {
        assert!(request(&site, method, "/index.htm", headers).starts_with("HTTP/1.1 404"));
    }
}

#[cfg(any(windows, unix))]
#[test]
fn refuses_linked_directory_even_after_startup() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("project");
    fs::create_dir(&root).unwrap();
    let page = root.join("index.html");
    fs::write(&page, "ok").unwrap();
    fs::write(dir.path().join("outside.html"), "private").unwrap();
    let (site, _) = Site::open(&root, &page).unwrap();
    #[cfg(unix)]
    use std::os::unix::fs::symlink as link;
    #[cfg(windows)]
    use std::os::windows::fs::symlink_dir as link;
    let result = link(dir.path(), root.join("linked"));
    #[cfg(windows)]
    if result
        .as_ref()
        .is_err_and(|e| e.raw_os_error() == Some(1314))
    {
        return; // Windows without Developer Mode or symlink privilege.
    }
    result.unwrap();
    assert!(Site::open(&root, &root.join("linked/outside.html")).is_err());
    assert!(request(&site, "GET", "/linked/outside.html", "").starts_with("HTTP/1.1 404"));
}
