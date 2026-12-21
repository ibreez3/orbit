import XCTest
@testable import Orbit

final class ThemeTests: XCTestCase {
    func testThemeFileIdentifiersMapToAppThemes() {
        XCTAssertEqual(AppTheme(themeFileID: "catppuccin-latte"), .catppuccinLatte)
        XCTAssertEqual(AppTheme(themeFileID: "catppuccin-frappe"), .catppuccinFrappe)
        XCTAssertEqual(AppTheme(themeFileID: "catppuccin-macchiato"), .catppuccinMacchiato)
        XCTAssertEqual(AppTheme(themeFileID: "catppuccin-mocha"), .catppuccinMocha)
        XCTAssertEqual(AppTheme(themeFileID: "tokyo_night"), .tokyoNight)
        XCTAssertEqual(AppTheme(themeFileID: "gruvbox-dark"), .gruvboxDark)
        XCTAssertEqual(AppTheme(themeFileID: "light"), .light)
        XCTAssertNil(AppTheme(themeFileID: "unknown-theme"))
    }

    func testCustomThemeIdentifiersRemainSelectable() {
        let custom = AppTheme(rawValue: "my-custom-theme")
        XCTAssertEqual(custom?.rawValue, "my-custom-theme")

        let alias = AppTheme(rawValue: "catppuccin-mocha")
        XCTAssertEqual(alias, .catppuccinMocha)
    }

    func testThemeManagerLoadsAllFourCatppuccinThemes() {
        ThemeManager.shared.loadThemes()
        for id in ["catppuccin-latte", "catppuccin-frappe", "catppuccin-macchiato", "catppuccin-mocha"] {
            XCTAssertNotNil(ThemeManager.shared.theme(withId: id), "Missing theme \(id)")
        }
    }

    func testThemeChromeProvidesCatppuccinPalettesAndMauveAccent() {
        let latte = ThemeChrome.chrome(for: .catppuccinLatte)
        XCTAssertEqual(latte.colorScheme, .light)
        XCTAssertTrue(latte.isCatppuccin)
        XCTAssertNotNil(latte.accent)

        for darkTheme in [AppTheme.catppuccinFrappe, .catppuccinMacchiato, .catppuccinMocha] {
            let chrome = ThemeChrome.chrome(for: darkTheme)
            XCTAssertEqual(chrome.colorScheme, .dark)
            XCTAssertTrue(chrome.isCatppuccin)
            XCTAssertNotNil(chrome.accent)
        }

        for plainTheme in [AppTheme.dark, .nord] {
            let chrome = ThemeChrome.chrome(for: plainTheme)
            XCTAssertFalse(chrome.isCatppuccin)
            XCTAssertNil(chrome.accent)
        }
    }
}
