import XCTest

final class NavigationTests: XCTestCase {
    @MainActor
    func testDemoNavigation() {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments += ["-ritmiq-demo-test"]
        app.launch()
        let start = app.buttons["Probar con tres pistas locales"]
        XCTAssertTrue(start.waitForExistence(timeout: 8))
        start.tap()
        let tabs = app.tabBars.firstMatch
        XCTAssertTrue(tabs.buttons["Inicio"].waitForExistence(timeout: 5))
        let home = XCTAttachment(screenshot: app.screenshot())
        home.name = "Inicio"
        home.lifetime = .keepAlways
        add(home)
        tabs.buttons["Buscar"].tap()
        let field = app.searchFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 4))
        field.tap()
        field.typeText("Prisma\n")
        XCTAssertTrue(app.buttons.containing(NSPredicate(format: "label CONTAINS 'Prisma'")).firstMatch.waitForExistence(timeout: 4))
        if !tabs.buttons["Descargas"].isHittable {
            let cancel = app.buttons.matching(NSPredicate(format: "label IN %@", ["Cancel", "Cancelar", "Cerrar", "Close"])).firstMatch
            if cancel.exists { cancel.tap() }
        }
        tabs.buttons["Descargas"].tap()
        let play = app.buttons["Reproducir sin conexión"]
        XCTAssertTrue(play.waitForExistence(timeout: 4))
        play.tap()
        XCTAssertTrue(app.buttons["Pausar"].waitForExistence(timeout: 5))
        app.buttons["Siguiente"].tap()
        app.buttons["Pausar"].tap()
        app.buttons["mini.open"].tap()
        XCTAssertTrue(app.buttons["Favoritas"].waitForExistence(timeout: 4))
        app.buttons["Favoritas"].tap()
        let player = XCTAttachment(screenshot: app.screenshot())
        player.name = "Reproductor"
        player.lifetime = .keepAlways
        add(player)
        app.buttons["Reproduciendo"].tap()
        tabs.buttons["Biblioteca"].tap()
        XCTAssertTrue(app.navigationBars["Mi biblioteca"].waitForExistence(timeout: 5))
        app.buttons["Nueva playlist"].tap()
        let dialog = app.alerts.firstMatch
        XCTAssertTrue(dialog.waitForExistence(timeout: 5))
        dialog.textFields.firstMatch.typeText("Mi selección")
        dialog.buttons["Crear"].tap()
        XCTAssertTrue(app.buttons.containing(NSPredicate(format: "label CONTAINS 'Mi selección'")).firstMatch.waitForExistence(timeout: 5))
    }
}
