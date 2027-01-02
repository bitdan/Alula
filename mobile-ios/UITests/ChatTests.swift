import XCTest

/// Uses the app like a user would, with the fake computer of `mobile-tools/` on this Mac. Its link works once,
/// so everything is one test.
@MainActor
final class ChatTests: XCTestCase {
    private let app = XCUIApplication()

    func testPairsAndChats() throws {
        guard let link = ProcessInfo.processInfo.environment["ALULA_FAKE_LINK"] else { throw XCTSkip("No fake computer") }
        continueAfterFailure = false
        app.launchArguments = ["-AppleLanguages", "(zh-Hans)"]
        app.launch()

        let field = app.textFields.firstMatch
        XCTAssert(field.waitForExistence(timeout: 20))
        field.tap()
        field.typeText(link)
        app.buttons["下一步"].tap()
        XCTAssert(app.buttons["连接"].waitForExistence(timeout: 5))
        keepPicture("1-confirm")
        app.buttons["连接"].tap()

        let session = row("重构同步层，消息不丢不重")
        let project = row("Winc")
        // Pairing and the first sync can take over 45 seconds on a busy simulator.
        XCTAssert(project.waitForExistence(timeout: 90))
        keepPicture("2-chats")
        checkAddresses()
        checkTransfer()
        checkOverview()
        checkNewChat()
        project.tap()
        XCTAssert(app.navigationBars["Winc"].waitForExistence(timeout: 5))
        revealSession(session)
        keepPicture("2-sessions")
        checkManaging(session)
        checkFiles()
        checkPictures()
        checkProgress()
        checkFinishing()
        revealSession(session)
        session.tap()
        let input = app.textViews["消息"]
        XCTAssert(input.waitForExistence(timeout: 10))
        // The end of the conversation is on the screen, not its beginning.
        let list = app.scrollViews["conversation_list"]
        let lastQuestion = list.staticTexts["第 150 个问题：断线以后怎么补齐？"]
        let result = list.buttons.matching(NSPredicate(format: "label CONTAINS '12 passed'")).firstMatch
        XCTAssert(lastQuestion.waitForExistence(timeout: 10) || result.exists,
                  "Long conversation did not show its tail. Texts: \(list.staticTexts.count), buttons: \(list.buttons.count)")
        XCTAssertFalse(app.buttons["回到最新"].exists)
        keepPicture("3-conversation")

        send("长回答", to: input)
        XCTAssert(app.buttons["停止"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["回到最新"].exists)
        scrollUp()
        XCTAssert(app.buttons["回到最新"].waitForExistence(timeout: 5))
        keepPicture("4-scrolled-away")
        app.buttons["回到最新"].tap()
        XCTAssert(app.buttons["回到最新"].waitForNonExistence(timeout: 5))
        app.buttons["停止"].tap()

        // Updates must be visible while streaming, and the final snapshot must arrive.
        XCTAssertTrue(app.buttons["发送"].waitForExistence(timeout: 10))
        send("流式验证", to: input)
        let streaming = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'STREAMBEGIN'")).firstMatch
        XCTAssertTrue(streaming.waitForExistence(timeout: 10))
        XCTAssertTrue(app.buttons["停止"].exists)
        let complete = app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'STREAMEND'")).firstMatch
        XCTAssertTrue(complete.waitForExistence(timeout: 30))

        // The connection breaks while the message is on its way at the latest. It arrives once.
        XCTAssert(app.buttons["发送"].waitForExistence(timeout: 10))
        send("断线", to: input)
        sleep(2)
        send("断线以后的话", to: input)
        let sent = app.staticTexts.matching(NSPredicate(format: "label == '断线以后的话'"))
        XCTAssert(sent.firstMatch.waitForExistence(timeout: 20))
        sleep(8)
        XCTAssertEqual(sent.count, 1)
        keepPicture("5-after-break")
    }

    /// The fake computer answers a text with another one.
    private func checkTransfer() {
        row("FAKE-PC").tap()
        let field = app.descendants(matching: .any)["transfer_input"].firstMatch
        XCTAssert(field.waitForExistence(timeout: 5))
        keepPicture("2-transfer-empty")
        field.tap()
        field.typeText("hello")
        app.buttons["发送"].tap()
        XCTAssert(app.staticTexts["收到：hello"].waitForExistence(timeout: 10) || app.buttons["收到：hello"].waitForExistence(timeout: 5))
        keepPicture("2-transfer")
        backFromDetail()
        XCTAssert(app.buttons["新聊天"].waitForExistence(timeout: 5))
    }

    /// Something is decided on without opening its session.
    private func checkOverview() {
        app.buttons["总览"].tap()
        let allow = app.buttons["允许"].firstMatch
        XCTAssert(allow.waitForExistence(timeout: 5))
        keepPicture("2-overview")
        allow.tap()
        XCTAssert(app.staticTexts["没有要你处理的"].waitForExistence(timeout: 10))
        XCTAssert(app.staticTexts["剩余额度"].exists)
        for (period, left) in [("5 小时", "62%"), ("每周", "84%"), ("每周", "9%")] {
            let row = NSPredicate(format: "label CONTAINS %@ AND label CONTAINS %@", period, left)
            XCTAssert(app.descendants(matching: .any).matching(row).firstMatch.waitForExistence(timeout: 5))
        }
        keepPicture("2-overview-calm")
        app.buttons["聊天"].tap()
    }

    private func checkNewChat() {
        app.buttons["新聊天"].tap()
        XCTAssert(app.staticTexts["从 Issue 新建"].waitForExistence(timeout: 5))
        keepPicture("2-new-chat")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
    }

    private func checkManaging(_ session: XCUIElement) {
        session.press(forDuration: 1)
        let rename = app.buttons["重命名"]
        XCTAssert(rename.waitForExistence(timeout: 5))
        XCTAssert(app.buttons["删除会话"].exists)
        keepPicture("2-menu")
        rename.tap()
        XCTAssert(app.alerts["重命名会话"].waitForExistence(timeout: 5))
        keepPicture("2-rename")
        app.alerts.buttons["取消"].tap()

        let archived = app.buttons["已归档"]
        for _ in 0..<6 where !archived.isHittable { app.swipeDown() }
        archived.tap()
        let navigation = app.navigationBars["已归档"]
        XCTAssert(navigation.waitForExistence(timeout: 5))
        let first = app.buttons.matching(NSPredicate(format: "label CONTAINS '去年的第 1 件事'")).firstMatch
        XCTAssert(first.waitForExistence(timeout: 10))
        keepPicture("2-archive")
        first.tap()
        let preview = app.navigationBars["去年的第 1 件事"]
        XCTAssert(preview.waitForExistence(timeout: 5))
        XCTAssert(app.descendants(matching: .any)["archive_preview_message"].firstMatch.waitForExistence(timeout: 10))
        XCTAssertFalse(app.textViews["消息"].exists)
        preview.buttons.firstMatch.tap()
        XCTAssert(navigation.waitForExistence(timeout: 5))
        XCTAssert(first.waitForExistence(timeout: 5))
        navigation.buttons.firstMatch.tap()
        XCTAssert(app.navigationBars["Winc"].waitForExistence(timeout: 5))
        revealSession(session)
    }

    private func checkFiles() {
        row("登录失败时重试：看改动和文件").tap()
        let changes = app.buttons["改动"]
        XCTAssert(changes.waitForExistence(timeout: 10))
        keepPicture("2-file-links")
        changes.tap()
        let changed = labeled("login.rs")
        XCTAssert(changed.waitForExistence(timeout: 5))
        keepPicture("2-changes")
        changed.tap()
        let openFile = app.buttons["open_changed_file"]
        XCTAssert(openFile.waitForExistence(timeout: 5))
        XCTAssertEqual(openFile.label, "打开文件")
        XCTAssert(app.staticTexts["+use crate::retry::retry;"].waitForExistence(timeout: 5))
        keepPicture("2-diff")
        openFile.tap()
        XCTAssert(app.staticTexts["use crate::retry::retry;"].firstMatch.waitForExistence(timeout: 5))
        keepPicture("2-file")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        backFromDetail()
        XCTAssert(row("登录失败时重试：看改动和文件").waitForExistence(timeout: 5))
    }

    private func checkPictures() {
        row("对话里的图片：一张、几张、很长的和取不到的").tap()
        let picture = app.buttons["第 1 张图片"].firstMatch
        XCTAssert(picture.waitForExistence(timeout: 10))
        sleep(1)
        keepPicture("2-pictures")
        // At the end are those that cannot be had.
        for _ in 0..<2 { app.swipeDown() }
        keepPicture("2-pictures-above")
        app.buttons.matching(NSPredicate(format: "label BEGINSWITH '第 ' AND label ENDSWITH ' 张图片' AND (value == '' OR value == nil)")).allElementsBoundByIndex.first { $0.isHittable }?.tap()
        XCTAssert(app.buttons["保存到相册"].waitForExistence(timeout: 5))
        sleep(1)
        keepPicture("2-picture")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["保存到相册"].waitForNonExistence(timeout: 5))
        backFromDetail()
        XCTAssert(row("对话里的图片：一张、几张、很长的和取不到的").waitForExistence(timeout: 5))
    }

    private func checkProgress() {
        row("每种状态各一个：计划、子代理、后台任务和 PR").tap()
        let plan = app.buttons["计划 2/5"]
        XCTAssert(plan.waitForExistence(timeout: 10))
        keepPicture("2-progress")
        plan.tap()
        XCTAssert(app.staticTexts["补测试"].waitForExistence(timeout: 5))
        keepPicture("2-plan")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        app.buttons["后台任务 2 个运行中"].tap()
        let server = labeled("npm run dev")
        XCTAssert(server.waitForExistence(timeout: 5))
        keepPicture("2-tasks")
        server.tap()
        XCTAssert(app.buttons["停止"].waitForExistence(timeout: 5))
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label CONTAINS 'ready in 420 ms'")).firstMatch.waitForExistence(timeout: 5))
        keepPicture("2-task")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        backFromDetail()
        XCTAssert(row("每种状态各一个：计划、子代理、后台任务和 PR").waitForExistence(timeout: 5))
    }

    /// Everything short of a decision: nothing is opened, taken back or removed.
    private func checkFinishing() {
        let opening = row("收尾：开 PR，移除工作树")
        revealSession(opening)
        opening.press(forDuration: 1)
        let open = app.buttons["开 PR"]
        XCTAssert(open.waitForExistence(timeout: 5))
        keepPicture("2-finish-menu")
        open.tap()
        XCTAssert(app.staticTexts["把分支「fix/login」推到 origin（bitdan/Alula），开一个 PR。"].waitForExistence(timeout: 10))
        keepPicture("2-open-pull")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        revealSession(opening)
        opening.press(forDuration: 1)
        let remove = app.buttons["移除工作树"]
        XCTAssert(remove.waitForExistence(timeout: 5))
        remove.tap()
        let keep = app.buttons["移除，保留分支"]
        XCTAssert(keep.waitForExistence(timeout: 10))
        keepPicture("2-remove-tree")
        keep.tap()
        XCTAssert(app.alerts.firstMatch.waitForExistence(timeout: 5))
        keepPicture("2-remove-tree-asks")
        app.alerts.buttons["取消"].tap()
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
    }

    /// XCTest can report a title behind the status bar as hittable. Keep it fully between the bars.
    private func revealSession(_ session: XCUIElement, file: StaticString = #filePath, line: UInt = #line) {
        if !session.exists { app.swipeDown() }
        let navigation = app.navigationBars.firstMatch
        let tabs = app.buttons["聊天"].firstMatch
        let maxDrags = 8
        for attempt in 0...maxDrags {
            let top = navigation.frame.maxY + 4
            let bottom = tabs.frame.minY - 4
            let title = session.exists ? session.frame : CGRect.null
            if !title.isEmpty && title.minY >= top && title.maxY <= bottom && session.isHittable { return }
            guard attempt < maxDrags else {
                XCTFail("Could not reveal session: \(session), title=\(title), visible Y=\(top)...\(bottom)", file: file, line: line)
                return
            }
            let above = !title.isEmpty && title.midY < (top + bottom) / 2
            let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            let end = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: above ? 0.75 : 0.25))
            start.press(forDuration: 0.05, thenDragTo: end, withVelocity: .slow, thenHoldForDuration: 0.2)
        }
    }

    private func checkAddresses() {
        app.buttons["设置"].tap()
        let data = app.staticTexts["数据与存储"]
        XCTAssert(data.waitForExistence(timeout: 5))
        keepPicture("2-settings")
        // The button label also includes the computer name and connection status.
        app.staticTexts["电脑"].tap()
        let diagnosis = app.buttons["连接诊断"]
        XCTAssert(diagnosis.waitForExistence(timeout: 5))
        diagnosis.tap()
        XCTAssert(app.staticTexts["已经连上这台电脑"].waitForExistence(timeout: 5))
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH '能用'")).firstMatch.waitForExistence(timeout: 10))
        keepPicture("2-diagnosis")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        app.buttons["聊天"].tap()
        XCTAssert(app.buttons["新聊天"].waitForExistence(timeout: 5))
    }

    /// A row in the chat or project list: rows carry `.isButton` and expose their texts as buttons.
    private func row(_ label: String) -> XCUIElement {
        app.buttons[label].firstMatch
    }

    /// An element with this exact label, whether exposed as static text or button inside a row.
    private func labeled(_ label: String) -> XCUIElement {
        app.descendants(matching: .any).matching(NSPredicate(format: "label == %@", label)).firstMatch
    }

    /// Returns from a session or device chat (detail column) back to the sidebar list on compact width.
    private func backFromDetail() {
        let back = app.navigationBars.buttons.element(boundBy: 0)
        if back.waitForExistence(timeout: 3), back.isHittable {
            back.tap()
            return
        }
        // Edge swipe from the leading side as iOS pop gesture.
        let from = app.coordinate(withNormalizedOffset: CGVector(dx: 0.01, dy: 0.5))
        let to = app.coordinate(withNormalizedOffset: CGVector(dx: 0.7, dy: 0.5))
        from.press(forDuration: 0.05, thenDragTo: to)
    }

    /// The list goes on behind the keyboard, where a swipe across its middle would end up.
    private func scrollUp() {
        let list = app.scrollViews["conversation_list"]
        let start = list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.2))
        start.press(forDuration: 0.05, thenDragTo: list.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45)))
    }

    private func send(_ text: String, to input: XCUIElement) {
        input.tap()
        input.typeText(text)
        app.buttons["发送"].tap()
    }

    private func keepPicture(_ name: String) {
        let picture = XCTAttachment(screenshot: app.screenshot())
        picture.name = name
        picture.lifetime = .keepAlways
        add(picture)
    }
}
