import XCTest
@testable import Orbit

final class Osc7DirectoryParserTests: XCTestCase {
    func testParsesFileUriWithHostAndPercentEncodedChineseAndSpaces() {
        let uri = "file://prod-node-01/var/log/%E5%BA%94%E7%94%A8%20logs/nginx/"
        XCTAssertEqual(Osc7DirectoryParser.parse(uri), "/var/log/应用 logs/nginx")
    }

    func testParsesRootAndLocalhostUri() {
        XCTAssertEqual(Osc7DirectoryParser.parse("file:///"), "/")
        XCTAssertEqual(Osc7DirectoryParser.parse("file://localhost/etc/nginx"), "/etc/nginx")
        XCTAssertEqual(Osc7DirectoryParser.parse("/home/ubuntu"), "/home/ubuntu")
    }

    func testRejectsRelativePathsAndControlCharacters() {
        XCTAssertNil(Osc7DirectoryParser.parse("relative/path"))
        XCTAssertNil(Osc7DirectoryParser.parse("file://host/var/log/%00evil"))
        XCTAssertNil(Osc7DirectoryParser.parse("file://host/var/\nlog"))
        XCTAssertNil(Osc7DirectoryParser.parse(""))
        XCTAssertNil(Osc7DirectoryParser.parse(nil))
    }

    func testDrawerStateIgnoresLocalAndUnfocusedPanes() {
        let suiteName = "Osc7Tests-\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: suiteName)!
        defer { defaults.removePersistentDomain(forName: suiteName) }

        let drawer = SftpDrawerState(defaults: defaults)
        drawer.updateTerminalDirectory(
            tabId: "tab-1",
            rawDirectory: "file://mac/Users/local",
            isLocal: true,
            isFocusedPane: true,
            debounceInterval: 0
        )
        XCTAssertNil(drawer.terminalDirectories["tab-1"])

        drawer.updateTerminalDirectory(
            tabId: "tab-1",
            rawDirectory: "file://remote/srv/app",
            isLocal: false,
            isFocusedPane: false,
            debounceInterval: 0
        )
        XCTAssertNil(drawer.terminalDirectories["tab-1"])

        drawer.updateTerminalDirectory(
            tabId: "tab-1",
            rawDirectory: "file://remote/srv/app",
            isLocal: false,
            isFocusedPane: true,
            debounceInterval: 0
        )
        XCTAssertEqual(drawer.terminalDirectories["tab-1"], "/srv/app")
    }
}
