import XCTest

final class NavigationTests: XCTestCase {
    @MainActor private func capture(_ name: String, _ app: XCUIApplication) {
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = name
        image.lifetime = .keepAlways
        add(image)
    }

    @MainActor private func launch(streak: Bool = false, social: Bool = false, tv: Bool = false) -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments += ["-ritmiq-demo-test"]
        if streak { app.launchArguments += ["-ritmiq-streak-test"] }
        if social { app.launchArguments += ["-ritmiq-social-test"] }
        if tv { app.launchArguments += ["-ritmiq-tv-test"] }
        app.launch()
        XCTAssertTrue(app.buttons["Probar con tres pistas locales"].waitForExistence(timeout: 8))
        return app
    }

    @MainActor func testTVLiveActivity() {
        let app = launch(social: true, tv: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Users"].tap()
        app.buttons["Abrir Jam"].tap()
        app.buttons["jam.tv.TV1234"].tap()
        XCTAssertTrue(app.buttons["Pausar Jam"].waitForExistence(timeout: 5))
        capture("TVStatus", app)
        let system = XCUIApplication(bundleIdentifier: "com.apple.springboard")
        func showNotifications() {
            let top = app.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.001))
            top.press(forDuration: 0.05, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.25, dy: 0.92)))
        }
        showNotifications()
        let pause = system.buttons["Pausar"].firstMatch
        let found = system.staticTexts["Luz de noche"].firstMatch.waitForExistence(timeout: 5)
        let shot = XCTAttachment(screenshot: XCUIScreen.main.screenshot())
        shot.name = "TVLock"
        shot.lifetime = .keepAlways
        add(shot)
        XCTAssertTrue(found)
        pause.tap()
        XCTAssertTrue(system.buttons["Reproducir"].firstMatch.waitForExistence(timeout: 5))
        system.buttons["Reproducir"].firstMatch.tap()
        XCTAssertTrue(pause.waitForExistence(timeout: 5))
        system.buttons["Siguiente"].firstMatch.tap()
        XCTAssertTrue(system.staticTexts["Horizonte"].firstMatch.waitForExistence(timeout: 5))
        system.buttons["Anterior"].firstMatch.tap()
        XCTAssertTrue(system.staticTexts["Luz de noche"].firstMatch.waitForExistence(timeout: 5))
        system.swipeUp()
        app.activate()
        XCTAssertTrue(app.staticTexts["Luz de noche"].firstMatch.waitForExistence(timeout: 5))
        app.buttons["Salir de la Jam"].tap()
        app.buttons["Salir"].tap()
        XCTAssertTrue(app.buttons["Iniciar Jam"].waitForExistence(timeout: 5))
        showNotifications()
        XCTAssertFalse(system.staticTexts["Luz de noche"].firstMatch.exists)
        system.swipeUp()
        app.activate()
    }

    @MainActor func testTVRemoteDemoOnly() {
        let app = launch(social: true, tv: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Users"].tap()
        app.buttons["Abrir Jam"].tap()
        let tv = app.buttons["jam.tv.TV1234"]
        XCTAssertTrue(tv.waitForExistence(timeout: 5))
        capture("TVDetectada", app)
        tv.tap()
        XCTAssertTrue(app.buttons["Pausar Jam"].waitForExistence(timeout: 5))
        app.buttons["Listo"].tap()
        let mini = app.buttons["mini.transport"]
        XCTAssertTrue(mini.waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["mini.open"].label.contains("Luz de noche"))
        XCTAssertEqual(mini.label, "Pausar")
        capture("TVMini", app)
        mini.tap()
        XCTAssertEqual(mini.label, "Reproducir")
        app.buttons["mini.open"].tap()
        XCTAssertTrue(app.staticTexts["REPRODUCIENDO EN TV"].waitForExistence(timeout: 5))
        app.buttons["player.transport"].tap()
        XCTAssertEqual(app.buttons["player.transport"].label, "Pausar")
        capture("TVPlayer", app)
        app.buttons["Cerrar"].tap()
        app.buttons["Mando de TV"].tap()
        app.buttons["Salir de la Jam"].tap()
        app.buttons["Salir"].tap()
        XCTAssertTrue(app.buttons["Iniciar Jam"].waitForExistence(timeout: 5))
        app.buttons["Listo"].tap()
        XCTAssertFalse(app.buttons["Mando de TV"].exists)
    }

    @MainActor func testJamAndNotificationsDemoOnly() {
        let app = launch(social: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Users"].tap()
        app.buttons["friends.Actividad"].tap()
        XCTAssertTrue(app.buttons["Marcar como leídas"].waitForExistence(timeout: 5))
        capture("Avisos", app)
        app.buttons["Marcar como leídas"].tap()
        XCTAssertFalse(app.buttons["Marcar como leídas"].exists)
        app.buttons["Abrir Jam"].tap()
        XCTAssertTrue(app.buttons["Iniciar Jam"].waitForExistence(timeout: 5))
        capture("CrearJam", app)
        app.buttons["Unirme"].tap()
        XCTAssertFalse(app.buttons["Unirme a la Jam"].isEnabled)
        app.textFields.firstMatch.tap()
        app.textFields.firstMatch.typeText("MUSIC2")
        XCTAssertTrue(app.buttons["Unirme a la Jam"].isEnabled)
        app.buttons["Crear"].tap()
        app.buttons["Iniciar Jam"].tap()
        XCTAssertTrue(app.buttons["Copiar código MUSIC2"].waitForExistence(timeout: 5))
        capture("SalaJam", app)
        app.buttons["Invitar"].firstMatch.tap()
        XCTAssertTrue(app.staticTexts["Alex"].waitForExistence(timeout: 5))
        app.buttons["Finalizar Jam"].tap()
        app.buttons["Finalizar"].tap()
        XCTAssertTrue(app.buttons["Iniciar Jam"].waitForExistence(timeout: 5))
    }

    @MainActor func testSocialDemoOnly() {
        let app = launch(social: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Users"].tap()
        app.buttons["friends.Solicitudes"].tap()
        XCTAssertTrue(app.buttons["Aceptar a Sol"].waitForExistence(timeout: 5))
        capture("Solicitudes", app)
        app.buttons["Aceptar a Sol"].tap()
        XCTAssertTrue(app.staticTexts["No tienes solicitudes pendientes"].waitForExistence(timeout: 4))
        app.buttons["friends.Solicitudes"].swipeLeft()
        app.buttons["friends.Buscar"].tap()
        let field = app.textFields.firstMatch
        XCTAssertTrue(field.waitForExistence(timeout: 4))
        field.tap()
        field.typeText("@luna\n")
        XCTAssertTrue(app.buttons["Añadir a Luna"].waitForExistence(timeout: 4))
        capture("Personas", app)
        app.buttons["Añadir a Luna"].tap()
        XCTAssertTrue(app.staticTexts["Enviada"].waitForExistence(timeout: 4))
        app.buttons["friends.Compartido"].tap()
        XCTAssertTrue(app.buttons["save.mix"].waitForExistence(timeout: 4))
        capture("Compartido", app)
        app.buttons["save.mix"].tap()
        XCTAssertTrue(app.staticTexts["Guardado"].waitForExistence(timeout: 4))
        app.buttons["tab.Library"].tap()
        XCTAssertTrue(app.buttons["Atardecer"].waitForExistence(timeout: 4))
        app.buttons["Primer pulso"].tap()
        app.buttons["Opciones de playlist"].tap()
        app.buttons["Compartir con amigos"].tap()
        XCTAssertTrue(app.buttons["Alex"].waitForExistence(timeout: 4))
        XCTAssertFalse(app.buttons["share.send"].isEnabled)
        app.buttons["Alex"].tap()
        app.buttons["Sol"].tap()
        capture("EnviarPlaylist", app)
        app.buttons["share.send"].tap()
        XCTAssertTrue(app.staticTexts["Enviado"].firstMatch.waitForExistence(timeout: 4))
        XCTAssertFalse(app.buttons["share.send"].isEnabled)
        app.buttons["Listo"].tap()
        app.buttons["Opciones de Aurora"].tap()
        app.buttons["Compartir con amigos"].tap()
        XCTAssertTrue(app.navigationBars["Compartir canción"].waitForExistence(timeout: 4))
        app.buttons["Listo"].tap()
    }

    @MainActor func testStreakWelcomeDailyAndReplay() {
        let app = launch(streak: true)
        app.buttons["Probar con tres pistas locales"].tap()
        let welcome = app.staticTexts["¡8 días seguidos!"]
        XCTAssertTrue(welcome.waitForExistence(timeout: 5))
        capture("Bienvenida", app)
        app.buttons["celebration.close"].tap()
        let daily = app.staticTexts["¡Día 8 de racha!"]
        XCTAssertTrue(daily.waitForExistence(timeout: 4))
        capture("RachaDiaria", app)
        app.buttons["celebration.close"].tap()
        XCTAssertTrue(app.buttons["stats.streak"].waitForExistence(timeout: 4))
        capture("RachaInicio", app)
        app.buttons["tab.Settings"].tap()
        app.buttons["Claro"].tap()
        app.buttons["tab.Home"].tap()
        XCTAssertTrue(app.buttons["stats.hours"].waitForExistence(timeout: 4))
        capture("RachaClaro", app)
        app.buttons["tab.Settings"].tap()
        app.buttons["Oscuro"].tap()
        app.buttons["tab.Home"].tap()
        app.buttons["stats.streak"].tap()
        XCTAssertTrue(app.buttons["award.days.7"].waitForExistence(timeout: 4))
        XCTAssertFalse(app.buttons["award.days.14"].isEnabled)
        capture("Trofeos", app)
        app.buttons["award.days.7"].tap()
        XCTAssertTrue(app.staticTexts["¡Primera semana!"].waitForExistence(timeout: 4))
        app.buttons["celebration.close"].tap()
        XCTAssertFalse(daily.exists)
    }

    @MainActor func testRealDemoPlaybackActivatesDayOnlyOnce() {
        let app = launch()
        app.buttons["Probar con tres pistas locales"].tap()
        XCTAssertTrue(app.buttons["stats.streak"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.staticTexts["¡Primer día!"].exists)
        app.buttons["Reproducir Descargados"].tap()
        let daily = app.staticTexts["¡Primer día!"]
        XCTAssertTrue(daily.waitForExistence(timeout: 12))
        app.buttons["celebration.close"].tap()
        app.buttons["mini.transport"].tap()
        XCTAssertTrue(app.buttons["stats.streak"].label.contains("Día cumplido"))
        XCTAssertFalse(daily.exists)
    }

    @MainActor func testAccessRoutesWithoutSubmitting() {
        let app = launch()
        guard app.buttons["Crear una"].exists else { return }
        capture("Acceso", app)
        app.buttons["Crear una"].tap()
        XCTAssertTrue(app.staticTexts["Crea tu cuenta"].waitForExistence(timeout: 4))
        app.buttons["Volver al inicio de sesión"].tap()
        app.buttons["¿Olvidaste tu contraseña?"].tap()
        XCTAssertTrue(app.buttons["Enviar enlace"].waitForExistence(timeout: 4))
    }

    @MainActor func testDemoNavigation() {
        let app = launch()
        app.buttons["Probar con tres pistas locales"].tap()
        XCTAssertTrue(app.buttons["tab.Home"].waitForExistence(timeout: 5))
        capture("Inicio", app)
        app.buttons["tab.Search"].tap()
        XCTAssertTrue(app.buttons["Reggaetón"].waitForExistence(timeout: 4))
        capture("Buscar", app)
        let field = app.textFields.firstMatch
        field.tap()
        field.typeText("Prisma\n")
        XCTAssertTrue(app.buttons.containing(NSPredicate(format: "label CONTAINS 'Prisma'")).firstMatch.waitForExistence(timeout: 4))
        app.buttons["tab.Library"].tap()
        XCTAssertTrue(app.buttons["Primer pulso"].waitForExistence(timeout: 5))
        capture("Biblioteca", app)
        app.buttons["Primer pulso"].tap()
        XCTAssertTrue(app.buttons["Reproducir playlist"].waitForExistence(timeout: 4))
        capture("Playlist", app)
        app.buttons["Volver"].tap()
        app.buttons["Artistas"].tap()
        XCTAssertTrue(app.buttons.containing(NSPredicate(format: "label CONTAINS 'Sesión local'")).firstMatch.waitForExistence(timeout: 4))
        app.buttons["Descargados"].tap()
        let play = app.buttons["Reproducir sin conexión"]
        XCTAssertTrue(play.waitForExistence(timeout: 4))
        play.tap()
        XCTAssertTrue(app.buttons["Pausar"].waitForExistence(timeout: 5))
        app.buttons["mini.open"].tap()
        XCTAssertTrue(app.buttons["Siguiente"].waitForExistence(timeout: 4))
        app.buttons["Siguiente"].tap()
        app.buttons["player.transport"].tap()
        XCTAssertTrue(app.staticTexts["Prisma"].firstMatch.exists)
        app.buttons["Favoritas"].firstMatch.tap()
        capture("Reproductor", app)
        app.buttons["Cola"].tap()
        XCTAssertTrue(app.buttons["Listo"].waitForExistence(timeout: 4))
        app.buttons["Listo"].tap()
        app.buttons["Cerrar"].tap()
        app.buttons["Playlists"].tap()
        app.buttons["Nueva playlist"].firstMatch.tap()
        let dialog = app.alerts.firstMatch
        XCTAssertTrue(dialog.waitForExistence(timeout: 5))
        dialog.textFields.firstMatch.typeText("Mi selección")
        dialog.buttons["Crear"].tap()
        XCTAssertTrue(app.buttons["Mi selección"].waitForExistence(timeout: 5))
        app.buttons["tab.Users"].tap()
        XCTAssertTrue(app.buttons["Actividad"].waitForExistence(timeout: 4))
        capture("Amigos", app)
        app.buttons["tab.Settings"].tap()
        XCTAssertTrue(app.buttons["Claro"].waitForExistence(timeout: 4))
        app.buttons["Claro"].tap()
        XCTAssertTrue(app.buttons["Claro"].isSelected)
        capture("Claro", app)
        app.buttons["Oscuro"].tap()
        capture("Ajustes", app)
        app.buttons["Salir de la prueba"].tap()
        XCTAssertTrue(app.buttons["Probar con tres pistas locales"].waitForExistence(timeout: 5))
    }
}
