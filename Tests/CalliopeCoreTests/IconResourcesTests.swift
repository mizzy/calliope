import Foundation
import Testing

struct IconResourcesTests {
    @Test
    func referencedIconsExistInResources() throws {
        let repositoryRoot = URL(fileURLWithPath: #filePath)
            .deletingLastPathComponent()
            .deletingLastPathComponent()
            .deletingLastPathComponent()
        let data = try Data(contentsOf: repositoryRoot.appendingPathComponent("Info.plist"))
        let plist = try #require(
            PropertyListSerialization.propertyList(from: data, format: nil) as? [String: Any]
        )
        let appIcon = try #require(plist["CFBundleIconFile"] as? String)
        let menuIcon = try #require(plist["tsInputMethodIconFileKey"] as? String)
        let component = try #require(plist["ComponentInputModeDict"] as? [String: Any])
        let modes = try #require(component["tsInputModeListKey"] as? [String: Any])
        let japanese = try #require(
            modes["com.github.mizzy.inputmethod.Calliope.Japanese"] as? [String: Any]
        )
        let modeMenuIcon = try #require(japanese["tsInputModeMenuIconFileKey"] as? String)
        let modePaletteIcon = try #require(japanese["tsInputModePaletteIconFileKey"] as? String)
        let resources = repositoryRoot.appendingPathComponent("Resources")

        for fileName in [appIcon + ".icns", menuIcon, modeMenuIcon, modePaletteIcon] {
            #expect(
                FileManager.default.fileExists(atPath: resources.appendingPathComponent(fileName).path),
                "\(fileName)がResourcesにありません。"
            )
        }
    }
}
