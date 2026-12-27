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

        let session = app.staticTexts["重构同步层，消息不丢不重"]
        let project = app.staticTexts["Winc"].firstMatch
        XCTAssert(project.waitForExistence(timeout: 20))
        keepPicture("2-chats")
        checkAddresses()
        checkTransfer()
        checkOverview()
        checkNewChat()
        project.tap()
        XCTAssert(app.navigationBars["Winc"].waitForExistence(timeout: 5))
        // Newer demo sessions can put the long conversation below the visible list.
        for _ in 0..<8 where !session.exists { app.swipeUp() }
        XCTAssert(session.waitForExistence(timeout: 5))
        keepPicture("2-sessions")
        checkManaging(session)
        checkFiles(session)
        checkPictures(session)
        checkProgress(session)
        checkFinishing(session)
        session.tap()
        let input = app.textViews["消息"]
        XCTAssert(input.waitForExistence(timeout: 10))
        // The end of the conversation is on the screen, not its beginning.
        XCTAssert(app.staticTexts["第 150 个问题：断线以后怎么补齐？"].waitForExistence(timeout: 10) || app.buttons.matching(NSPredicate(format: "label CONTAINS '12 passed'")).firstMatch.exists)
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
        app.staticTexts["FAKE-PC"].firstMatch.tap()
        let field = app.descendants(matching: .any)["transfer_input"].firstMatch
        XCTAssert(field.waitForExistence(timeout: 5))
        keepPicture("2-transfer-empty")
        field.tap()
        field.typeText("hello")
        app.buttons["发送"].tap()
        XCTAssert(app.staticTexts["收到：hello"].waitForExistence(timeout: 10) || app.buttons["收到：hello"].waitForExistence(timeout: 5))
        keepPicture("2-transfer")
        app.navigationBars.buttons.firstMatch.tap()
        XCTAssert(app.navigationBars["聊天"].waitForExistence(timeout: 5))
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
        for _ in 0..<4 where !archived.isHittable { app.swipeUp() }
        archived.tap()
        XCTAssert(app.navigationBars["已归档"].waitForExistence(timeout: 5))
        keepPicture("2-archive")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        for _ in 0..<4 where !session.isHittable { app.swipeDown() }
    }

    private func checkFiles(_ session: XCUIElement) {
        app.staticTexts["登录失败时重试：看改动和文件"].tap()
        let changes = app.buttons["改动"]
        XCTAssert(changes.waitForExistence(timeout: 10))
        keepPicture("2-file-links")
        changes.tap()
        let changed = app.staticTexts["login.rs"]
        XCTAssert(changed.waitForExistence(timeout: 5))
        keepPicture("2-changes")
        changed.tap()
        let openFile = app.buttons["open_changed_file"]
        XCTAssert(openFile.waitForExistence(timeout: 5))
        XCTAssertEqual(openFile.label, "打开文件")
        XCTAssert(app.staticTexts["+use crate::retry::retry;"].waitForExistence(timeout: 5))
        keepPicture("2-diff")
        openFile.tap()
        XCTAssert(app.staticTexts["use crate::retry::retry;"].waitForExistence(timeout: 5))
        keepPicture("2-file")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        // On a phone the list is one step back.
        if !session.isHittable { app.navigationBars.buttons.firstMatch.tap() }
        XCTAssert(session.waitForExistence(timeout: 5))
    }

    private func checkPictures(_ session: XCUIElement) {
        app.staticTexts["对话里的图片：一张、几张、很长的和取不到的"].tap()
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
        // On a phone the list is one step back.
        if !session.isHittable { app.navigationBars.buttons.firstMatch.tap() }
        XCTAssert(session.waitForExistence(timeout: 5))
    }

    private func checkProgress(_ session: XCUIElement) {
        app.staticTexts["每种状态各一个：计划、子代理、后台任务和 PR"].tap()
        let plan = app.buttons["计划 2/5"]
        XCTAssert(plan.waitForExistence(timeout: 10))
        keepPicture("2-progress")
        plan.tap()
        XCTAssert(app.staticTexts["补测试"].waitForExistence(timeout: 5))
        keepPicture("2-plan")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        app.buttons["后台任务 2 个运行中"].tap()
        let server = app.staticTexts["npm run dev"]
        XCTAssert(server.waitForExistence(timeout: 5))
        keepPicture("2-tasks")
        server.tap()
        XCTAssert(app.buttons["停止"].waitForExistence(timeout: 5))
        XCTAssert(app.staticTexts["  ready in 420 ms"].waitForExistence(timeout: 5))
        keepPicture("2-task")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        // On a phone the list is one step back.
        if !session.isHittable { app.navigationBars.buttons.firstMatch.tap() }
        XCTAssert(session.waitForExistence(timeout: 5))
    }

    /// Everything short of a decision: nothing is opened, taken back or removed.
    private func checkFinishing(_ session: XCUIElement) {
        let opening = app.cells.containing(.staticText, identifier: "收尾：开 PR，移除工作树").firstMatch
        let frame = app.frame
        let visibleRows = (frame.minY + frame.height * 0.28)...(frame.minY + frame.height * 0.75)
        let higher = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.45))
        let lower = app.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.68))
        for _ in 0..<6 {
            let center = opening.frame.midY
            if opening.isHittable && visibleRows.contains(center) { break }
            if opening.exists && center < visibleRows.lowerBound {
                higher.press(forDuration: 0.05, thenDragTo: lower, withVelocity: .slow, thenHoldForDuration: 0.2)
            } else {
                lower.press(forDuration: 0.05, thenDragTo: higher, withVelocity: .slow, thenHoldForDuration: 0.2)
            }
        }
        XCTAssertTrue(opening.isHittable && visibleRows.contains(opening.frame.midY))
        opening.press(forDuration: 1)
        let open = app.buttons["开 PR"]
        XCTAssert(open.waitForExistence(timeout: 5))
        keepPicture("2-finish-menu")
        open.tap()
        XCTAssert(app.staticTexts["把分支「fix/login」推到 origin（bitdan/Alula），开一个 PR。"].waitForExistence(timeout: 10))
        keepPicture("2-open-pull")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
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
        for _ in 0..<4 where !session.isHittable { app.swipeDown() }
    }

    private func checkAddresses() {
        app.buttons["设置"].tap()
        XCTAssert(app.staticTexts["数据与存储"].waitForExistence(timeout: 5))
        keepPicture("2-settings")
        app.staticTexts["电脑"].tap()
        let diagnosis = app.buttons["连接诊断"]
        XCTAssert(diagnosis.waitForExistence(timeout: 5))
        diagnosis.tap()
        XCTAssert(app.staticTexts["已经连上这台电脑"].waitForExistence(timeout: 5))
        XCTAssert(app.staticTexts.matching(NSPredicate(format: "label BEGINSWITH '能用'")).firstMatch.waitForExistence(timeout: 10))
        keepPicture("2-diagnosis")
        app.swipeUp()
        let field = app.textFields.firstMatch
        XCTAssert(field.waitForExistence(timeout: 5))
        field.tap()
        // Nothing listens there. The keyboard adds it as well.
        field.typeText("127.0.0.1:27899\n")
        XCTAssert(app.staticTexts["被拒绝"].waitForExistence(timeout: 10))
        keepPicture("2-refused")
        app.buttons["关闭"].tap()
        XCTAssert(app.buttons["关闭"].waitForNonExistence(timeout: 5))
        app.buttons["聊天"].tap()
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
