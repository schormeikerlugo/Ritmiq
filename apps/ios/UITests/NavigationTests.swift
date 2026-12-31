import XCTest

final class NavigationTests: XCTestCase {
    @MainActor private func capture(_ name: String, _ app: XCUIApplication) {
        let image = XCTAttachment(screenshot: app.screenshot())
        image.name = name
        image.lifetime = .keepAlways
        add(image)
    }

    @MainActor private func launch(streak: Bool = false, social: Bool = false, tv: Bool = false, host: Bool = false,
                                   music: Bool = false, scroll: Bool = false, reduced: Bool = false,
                                   lyrics: Bool = false, downloads: Bool = false) -> XCUIApplication {
        continueAfterFailure = false
        let app = XCUIApplication()
        app.launchArguments += ["-ritmiq-demo-test"]
        if streak { app.launchArguments += ["-ritmiq-streak-test"] }
        if social { app.launchArguments += ["-ritmiq-social-test"] }
        if tv { app.launchArguments += ["-ritmiq-tv-test"] }
        if host { app.launchArguments += ["-ritmiq-host-test"] }
        if music { app.launchArguments += ["-ritmiq-music-test"] }
        if scroll { app.launchArguments += ["-ritmiq-scroll-test"] }
        if lyrics { app.launchArguments += ["-ritmiq-karaoke-test"] }
        if downloads { app.launchArguments += ["-ritmiq-download-test"] }
        if reduced { app.launchArguments += ["-ritmiq-reduce-motion-test"] }
        app.launch()
        XCTAssertTrue(app.buttons["Probar con tres pistas locales"].waitForExistence(timeout: 8))
        return app
    }

    @MainActor private func backFromEdge(_ app: XCUIApplication) {
        let start = app.coordinate(withNormalizedOffset: CGVector(dx: 0.008, dy: 0.44))
        start.press(forDuration: 0.06, thenDragTo: app.coordinate(withNormalizedOffset: CGVector(dx: 0.85, dy: 0.44)))
    }

    @MainActor func testNativePreferences() {
        let app = launch()
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Settings"].tap()
        XCTAssertTrue(app.buttons["Ecualizador"].waitForExistence(timeout: 4))
        capture("Preferencias", app)
        app.buttons["Ecualizador"].tap()
        XCTAssertTrue(app.buttons["Restablecer a plano"].waitForExistence(timeout: 4))
        capture("Ecualizador", app)
        backFromEdge(app)
        app.buttons["Reproducción y sonido"].tap()
        XCTAssertTrue(app.sliders["Crossfade"].waitForExistence(timeout: 4))
        capture("Sonido", app)
        backFromEdge(app)
        app.swipeUp()
        app.buttons["Descargas y sincronización"].tap()
        XCTAssertTrue(app.buttons["Limpiar caché de carátulas"].waitForExistence(timeout: 4))
        capture("Espacio", app)
        backFromEdge(app)
        app.buttons["Diagnóstico"].tap()
        XCTAssertTrue(app.buttons["Copiar informe de diagnóstico"].waitForExistence(timeout: 4))
        backFromEdge(app)
        app.buttons["Mi actividad"].tap()
        app.buttons["Año"].tap()
        XCTAssertTrue(app.buttons["Año"].isSelected)
    }

    @MainActor func testPlaylistDragAndEdgeBack() {
        let app = launch(scroll: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Recorrido"].tap()
        let first = app.buttons["Reproducir Pista 1"]
        let third = app.buttons["Reproducir Pista 3"]
        XCTAssertTrue(third.waitForExistence(timeout: 4))
        capture("OrdenInicial", app)
        third.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.5))
            .press(forDuration: 0.8, thenDragTo: first.coordinate(withNormalizedOffset: CGVector(dx: 0.5, dy: 0.08)),
                   withVelocity: .slow, thenHoldForDuration: 0.3)
        capture("OrdenArrastre", app)
        XCTAssertLessThan(third.frame.midY, first.frame.midY)
        app.buttons["Ordenar canciones"].tap()
        capture("OrdenEditar", app)
        app.buttons["Terminar de ordenar"].tap()
        app.buttons["Opciones de Pista 3"].tap()
        app.buttons["Mover en la playlist"].tap()
        app.buttons["Mover al final"].tap()
        XCTAssertTrue(first.isHittable)
        for _ in 0..<3 { app.collectionViews["playlist.list"].swipeUp() }
        capture("OrdenFinal", app)
        XCTAssertTrue(third.isHittable)
        XCTAssertGreaterThan(third.frame.minY, app.buttons["Reproducir Pista 24"].frame.minY)
        backFromEdge(app)
        XCTAssertTrue(app.buttons["Recorrido"].waitForExistence(timeout: 4))
        app.buttons["Recorrido"].tap()
        XCTAssertTrue(first.waitForExistence(timeout: 4))
        XCTAssertGreaterThan(app.buttons["Reproducir Pista 4"].frame.minY, first.frame.minY)
        XCTAssertFalse(third.isHittable)
    }

    @MainActor func testEdgeBackThroughAlbumArtistAndActivity() {
        let app = launch(music: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["stats.streak"].tap()
        XCTAssertTrue(app.buttons["award.days.7"].waitForExistence(timeout: 4))
        backFromEdge(app)
        XCTAssertTrue(app.buttons["stats.streak"].waitForExistence(timeout: 4))
        app.buttons["tab.Library"].tap()
        app.buttons["Artistas"].tap()
        let artist = app.buttons.matching(NSPredicate(format: "label CONTAINS 'Sesión local' AND label CONTAINS 'Artista'")).firstMatch
        artist.tap()
        let album = app.buttons["Álbum Sesión nocturna"]
        album.tap()
        XCTAssertTrue(app.buttons["Guardar álbum"].waitForExistence(timeout: 4))
        backFromEdge(app)
        XCTAssertTrue(album.waitForExistence(timeout: 4))
        backFromEdge(app)
        XCTAssertTrue(artist.waitForExistence(timeout: 4))
    }

    @MainActor func testOrderHandlesAndSearchKeepCurrentPlayback() {
        let app = launch(scroll: true, reduced: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Recorrido"].tap()
        let field = app.textFields["Buscar en esta playlist"]
        field.tap()
        field.typeText("Pista 1\n")
        XCTAssertFalse(app.buttons["Ordenar canciones"].isEnabled)
        app.buttons["Borrar"].tap()
        XCTAssertTrue(app.buttons["Ordenar canciones"].isEnabled)
        app.buttons["Reproducir Pista 1"].tap()
        app.buttons["Pausar Pista 1"].tap()
        let first = app.buttons["Reanudar Pista 1"]
        let third = app.buttons["Reproducir Pista 3"]
        let y1 = first.frame.midY
        let y3 = third.frame.midY
        app.buttons["Ordenar canciones"].tap()
        let grip = app.coordinate(withNormalizedOffset: CGVector(dx: 0.925, dy: y1 / app.frame.height))
        grip.press(forDuration: 0.3, thenDragTo: grip.withOffset(CGVector(dx: 0, dy: y3 - y1 + 18)),
                   withVelocity: .slow, thenHoldForDuration: 0.3)
        capture("OrdenTirador", app)
        app.buttons["Terminar de ordenar"].tap()
        XCTAssertGreaterThan(first.frame.midY, third.frame.midY)
        XCTAssertTrue(app.buttons["mini.open"].label.contains("Pista 1"))
        XCTAssertEqual(app.buttons["mini.transport"].label, "Reproducir")
        app.buttons["Seleccionar canciones"].tap()
        XCTAssertFalse(app.buttons["Ordenar canciones"].isEnabled)
        app.buttons["Salir de selección"].tap()
        app.buttons["playlist.transport"].tap()
        XCTAssertTrue(app.buttons["mini.open"].label.contains("La canción"))
    }

    @MainActor func testArtistPanelAndSongEditor() {
        let app = launch(scroll: true, lyrics: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Reproducir Recorrido"].tap()
        app.buttons["mini.open"].tap()
        app.buttons["player.transport"].tap()
        app.buttons["Opciones de Pista 1"].firstMatch.tap()
        app.buttons["Editar canción"].firstMatch.tap()
        XCTAssertTrue(app.navigationBars["Editar canción"].waitForExistence(timeout: 4))
        capture("Editor113", app)
        app.buttons["Cancelar"].firstMatch.tap()
        let artist = app.buttons["Ver artista: Ritmiq"]
        XCTAssertTrue(app.buttons["player.transport"].waitForExistence(timeout: 4))
        let start = app.coordinate(withNormalizedOffset: .init(dx: 0.53, dy: 0.86))
        start.press(forDuration: 0.12, thenDragTo: app.coordinate(withNormalizedOffset: .init(dx: 0.53, dy: 0.17)))
        XCTAssertTrue(artist.waitForExistence(timeout: 5))
        let heading = app.staticTexts["TUS CANCIONES DE RITMIQ"]
        if !heading.isHittable { app.swipeUp() }
        XCTAssertTrue(heading.isHittable)
        capture("Artista113", app)
        artist.tap()
        XCTAssertTrue(app.buttons["Guardar discografía"].waitForExistence(timeout: 5))
        XCTAssertTrue(app.buttons["mini.open"].label.contains("Pista 1"))
    }

    @MainActor func testCoverSwipeAndKaraoke() {
        let app = launch(scroll: true, lyrics: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Settings"].tap()
        app.buttons["Expresiva"].tap()
        XCTAssertTrue(app.buttons["Expresiva"].isSelected)
        capture("Intensidad", app)
        app.buttons["Equilibrada"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Reproducir Recorrido"].tap()
        app.buttons["mini.open"].tap()
        XCTAssertTrue(app.buttons["Mostrar letra"].waitForExistence(timeout: 5))
        let right = app.coordinate(withNormalizedOffset: CGVector(dx: 0.76, dy: 0.31))
        let left = app.coordinate(withNormalizedOffset: CGVector(dx: 0.24, dy: 0.31))
        right.press(forDuration: 0.1, thenDragTo: left)
        XCTAssertTrue(app.staticTexts.containing(NSPredicate(format: "label BEGINSWITH 'La canción'")).firstMatch.waitForExistence(timeout: 4))
        left.press(forDuration: 0.1, thenDragTo: right)
        XCTAssertTrue(app.staticTexts["Pista 1"].firstMatch.waitForExistence(timeout: 4))
        app.buttons["Visualizador"].tap()
        capture("Ambiente", app)
        app.buttons["Visualizador"].tap()
        app.buttons["Mostrar letra"].tap()
        let active = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Verso' AND selected == true")).firstMatch
        XCTAssertTrue(active.waitForExistence(timeout: 4))
        capture("Karaoke", app)
        app.buttons["player.transport"].tap()
        app.scrollViews.firstMatch.swipeUp()
        XCTAssertTrue(app.buttons["Volver a la letra actual"].waitForExistence(timeout: 4))
        capture("LetraManual", app)
        app.buttons["Volver a la letra actual"].tap()
        XCTAssertTrue(active.isHittable)
        let other = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Verso' AND selected == false")).allElementsBoundByIndex.first { $0.isHittable }
        guard let other else { XCTFail("Falta otro verso visible"); return }
        let title = other.label
        other.tap()
        XCTAssertTrue(app.buttons[title].isSelected)
        app.buttons["Ocultar letra"].tap()
        XCTAssertTrue(app.buttons["Visualizador"].waitForExistence(timeout: 4))
    }

    @MainActor func testDownloadStatesAndCancellation() {
        let app = launch(scroll: true, downloads: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Recorrido"].tap()
        XCTAssertTrue(app.staticTexts["1 de 24 descargadas"].waitForExistence(timeout: 5))
        capture("DescargasLista", app)
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["Descargados"].tap()
        let cancel = app.buttons["Cancelar descarga de Pista 3"]
        XCTAssertTrue(cancel.waitForExistence(timeout: 4))
        XCTAssertFalse(app.buttons["Cancelar descarga de Pista 5"].exists)
        XCTAssertTrue(app.buttons["Reintentar descarga de Pista 6"].exists)
        capture("Descargas", app)
        app.buttons["Priorizar descarga de Pista 4"].tap()
        app.buttons["Pausar descargas"].tap()
        XCTAssertTrue(app.staticTexts["Descargas en pausa"].waitForExistence(timeout: 3))
        app.buttons["Reanudar descargas"].tap()
        XCTAssertTrue(app.buttons["Pausar descargas"].waitForExistence(timeout: 3))
        cancel.tap()
        XCTAssertFalse(cancel.exists)
        XCTAssertTrue(app.buttons["Cancelar descarga de Pista 4"].exists)
    }

    @MainActor func testLightKaraokeFollowsPlaybackWithReducedMotion() {
        let app = launch(scroll: true, reduced: true, lyrics: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Settings"].tap()
        app.buttons["Claro"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Reproducir Recorrido"].tap()
        app.buttons["mini.open"].tap()
        app.buttons["Mostrar letra"].tap()
        let active = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Verso' AND selected == true")).firstMatch
        XCTAssertTrue(active.waitForExistence(timeout: 4))
        let original = active.label
        let changed = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Verso' AND label != %@ AND selected == true", original)).firstMatch
        XCTAssertTrue(changed.waitForExistence(timeout: 4))
        app.buttons["player.transport"].tap()
        capture("KaraokeClaro", app)
        XCTAssertTrue(active.isHittable)
        XCTAssertEqual(active.frame.midY, app.scrollViews.firstMatch.frame.midY, accuracy: 30)
        app.buttons["Cerrar"].tap()
        app.buttons["tab.Settings"].tap()
        app.buttons["Oscuro"].tap()
    }

    @MainActor func testPlayingIndicatorsAndPlayerTransition() {
        let app = launch(scroll: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Reproducir Recorrido"].tap()
        XCTAssertTrue(app.buttons["Pausar Recorrido"].waitForExistence(timeout: 4))
        capture("PulsoBiblioteca", app)
        app.buttons["Pausar Recorrido"].tap()
        XCTAssertEqual(app.buttons["mini.transport"].label, "Reproducir")
        app.buttons["Reanudar Recorrido"].tap()
        app.buttons["Recorrido"].tap()
        XCTAssertTrue(app.buttons["Pausar Pista 1"].waitForExistence(timeout: 4))
        capture("PulsoLista", app)
        app.buttons["mini.open"].tap()
        XCTAssertTrue(app.buttons["player.transport"].waitForExistence(timeout: 4))
        capture("HaloActivo", app)
        app.buttons["Siguiente"].tap()
        app.buttons["Siguiente"].tap()
        app.buttons["player.transport"].tap()
        XCTAssertTrue(app.staticTexts["Pista 3"].firstMatch.waitForExistence(timeout: 4))
        capture("HaloPausa", app)
        app.buttons["Cerrar"].tap()
        XCTAssertTrue(app.buttons["Reanudar Pista 3"].waitForExistence(timeout: 4))
        XCTAssertTrue(app.buttons["mini.open"].label.contains("Pista 3"))
    }

    @MainActor func testReducedMotionKeepsPlaybackAndFavoriteControls() {
        let app = launch(scroll: true, reduced: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Recorrido"].tap()
        app.buttons["Reproducir Pista 1"].tap()
        XCTAssertTrue(app.buttons["Pausar Pista 1"].waitForExistence(timeout: 4))
        capture("MovimientoReducido", app)
        app.buttons["mini.open"].tap()
        app.buttons["Favoritas"].firstMatch.tap()
        XCTAssertEqual(app.buttons["Favoritas"].firstMatch.value as? String, "Sí")
        app.buttons["Visualizador"].tap()
        capture("ReproductorReducido", app)
        app.buttons["Visualizador"].tap()
        app.buttons["player.transport"].tap()
        app.buttons["Cerrar"].tap()
        XCTAssertTrue(app.buttons["Reanudar Pista 1"].waitForExistence(timeout: 4))
        XCTAssertTrue(app.buttons["Quitar Pista 1 de Favoritas"].exists)
    }

    @MainActor func testRepeatedPlayerPresentation() {
        let app = launch(scroll: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Reproducir Recorrido"].tap()
        XCTAssertTrue(app.buttons["mini.open"].waitForExistence(timeout: 4))
        let options = XCTMeasureOptions()
        options.iterationCount = 3
        measure(metrics: [XCTCPUMetric(application: app), XCTMemoryMetric(application: app)], options: options) {
            app.buttons["mini.open"].tap()
            XCTAssertTrue(app.buttons["player.transport"].waitForExistence(timeout: 4))
            app.buttons["Siguiente"].tap()
            app.buttons["Cerrar"].tap()
            XCTAssertTrue(app.buttons["mini.open"].waitForExistence(timeout: 4))
        }
        XCTAssertEqual(app.buttons["mini.transport"].label, "Pausar")
    }

    @MainActor func testLongPlaylistAndBottomClearance() {
        let app = launch(music: true, scroll: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        let spotify = app.buttons["Importar de Spotify"]
        XCTAssertGreaterThan(spotify.frame.midX, app.buttons["Buscar en biblioteca"].frame.midX)
        XCTAssertGreaterThanOrEqual(spotify.frame.height, 44)
        capture("BibliotecaSpotify", app)
        app.buttons["Recorrido"].tap()
        let scroll = app.collectionViews["playlist.list"]
        XCTAssertTrue(app.buttons["Seleccionar canciones"].waitForExistence(timeout: 5))
        capture("ListaInicial", app)
        app.buttons["Seleccionar canciones"].tap()
        app.buttons["Seleccionar Pista 1"].tap()
        app.buttons["Seleccionar Pista 3"].tap()
        capture("Seleccion", app)
        app.buttons["Salir de selección"].tap()
        for _ in 0..<3 { scroll.swipeUp() }
        let menu = app.buttons["Opciones de Pista 24"]
        XCTAssertTrue(menu.isHittable)
        XCTAssertFalse(app.buttons["mini.open"].exists)
        XCTAssertLessThanOrEqual(menu.frame.maxY + 20, app.buttons["tab.Library"].frame.minY)
        capture("FinSinMini", app)
        app.buttons["Reproducir Pista 24"].tap()
        XCTAssertTrue(app.buttons["mini.open"].waitForExistence(timeout: 4))
        capture("AlAparecerMini", app)
        XCTAssertTrue(menu.isHittable)
        XCTAssertLessThanOrEqual(menu.frame.maxY + 20, app.buttons["mini.open"].frame.minY)
        app.buttons["Pausar Pista 24"].tap()
        XCTAssertEqual(app.buttons["mini.transport"].label, "Reproducir")
        app.buttons["Añadir Pista 24 a Favoritas"].tap()
        XCTAssertTrue(app.buttons["Quitar Pista 24 de Favoritas"].waitForExistence(timeout: 4))
        capture("FinConMini", app)
        app.buttons["Reanudar Pista 24"].tap()
        XCTAssertEqual(app.buttons["mini.transport"].label, "Pausar")
        menu.tap()
        XCTAssertTrue(app.buttons["Añadir a la cola"].waitForExistence(timeout: 4))
    }

    @MainActor func testSelectionKeepsOriginalOrderAndLastRowAccessible() {
        let app = launch(scroll: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Settings"].tap()
        app.buttons["Claro"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Recorrido"].tap()
        app.buttons["Reproducir Pista 1"].tap()
        app.buttons["Pausar Pista 1"].tap()
        app.buttons["Seleccionar canciones"].tap()
        app.buttons["Seleccionar Pista 3"].tap()
        app.buttons["Seleccionar Pista 1"].tap()
        for _ in 0..<3 { app.collectionViews["playlist.list"].swipeUp() }
        let last = app.buttons["Seleccionar Pista 24"]
        XCTAssertTrue(last.isHittable)
        XCTAssertLessThanOrEqual(last.frame.maxY + 12, app.buttons["Reproducir selección"].frame.minY)
        last.tap()
        capture("SeleccionFinal", app)
        app.buttons["Reproducir selección"].tap()
        XCTAssertTrue(app.buttons["mini.open"].label.contains("Pista 1"))
        app.buttons["mini.open"].tap()
        app.buttons["Siguiente"].tap()
        XCTAssertTrue(app.staticTexts["Pista 3"].firstMatch.waitForExistence(timeout: 4))
        app.buttons["Siguiente"].tap()
        XCTAssertTrue(app.staticTexts["Pista 24"].firstMatch.waitForExistence(timeout: 4))
        app.buttons["Cerrar"].tap()
        app.buttons["tab.Settings"].tap()
        app.buttons["Oscuro"].tap()
    }

    @MainActor func testMusicImportAndArtistDemoOnly() {
        let app = launch(music: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Library"].tap()
        app.buttons["Importar de Spotify"].tap()
        capture("EnlaceSpotify", app)
        let field = app.textFields["Enlace de Spotify"]
        field.tap()
        field.typeText("spotify:playlist:0123456789abcdefghijAB")
        app.buttons["Ver playlist"].tap()
        XCTAssertTrue(app.buttons["Guardar playlist"].waitForExistence(timeout: 5))
        app.buttons["Deseleccionar todas"].tap()
        XCTAssertFalse(app.buttons["Guardar playlist"].isEnabled)
        app.buttons["Seleccionar todas"].tap()
        app.buttons["Prisma"].tap()
        XCTAssertEqual(app.buttons["Guardar playlist"].value as? String, "2 canciones")
        capture("Spotify", app)
        app.buttons["Guardar playlist"].tap()
        XCTAssertTrue(app.buttons["Pulso verde"].waitForExistence(timeout: 5))
        app.buttons["Pulso verde"].tap()
        XCTAssertTrue(app.buttons["Opciones de Órbita"].waitForExistence(timeout: 4))
        XCTAssertFalse(app.buttons["Opciones de Prisma"].exists)
        app.navigationBars.buttons.firstMatch.tap()
        app.buttons["Artistas"].tap()
        app.buttons.matching(NSPredicate(format: "label CONTAINS 'Sesión local' AND label CONTAINS 'Artista'")).firstMatch.tap()
        XCTAssertTrue(app.buttons["Guardar discografía"].waitForExistence(timeout: 5))
        capture("Artista", app)
        app.buttons["Álbum Sesión nocturna"].tap()
        XCTAssertTrue(app.buttons["Guardar álbum"].waitForExistence(timeout: 5))
        capture("Album", app)
        app.buttons["Guardar álbum"].tap()
        XCTAssertTrue(app.buttons["Guardado"].waitForExistence(timeout: 4))
        app.buttons["tab.Library"].tap()
        app.buttons["Playlists"].tap()
        XCTAssertTrue(app.buttons["Ritmiq · Sesión local – Sesión nocturna"].waitForExistence(timeout: 4))
    }

    @MainActor func testJamHostDemoOnly() {
        let app = launch(social: true, host: true)
        app.buttons["Probar con tres pistas locales"].tap()
        app.buttons["tab.Users"].tap()
        app.buttons["Abrir Jam"].tap()
        app.buttons["Iniciar Jam"].tap()
        XCTAssertTrue(app.buttons["Ordenar Horizonte"].waitForExistence(timeout: 5))
        app.buttons["Ordenar Horizonte"].tap()
        app.buttons["Mover al principio"].tap()
        XCTAssertLessThan(app.buttons["Ordenar Horizonte"].frame.minY, app.buttons["Ordenar Aurora"].frame.minY)
        capture("ColaJam", app)
        app.buttons["Personas (3)"].tap()
        capture("ParticipantesJam", app)
        app.buttons["Gestionar a Sol"].tap()
        app.buttons["Expulsar de la Jam"].tap()
        app.buttons["Expulsar"].tap()
        XCTAssertTrue(app.buttons["Personas (2)"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Gestionar a Sol"].exists)
        app.buttons["Cambiar código"].tap()
        app.buttons["Generar código nuevo"].tap()
        let updated = app.buttons.matching(NSPredicate(format: "label BEGINSWITH 'Copiar código ' AND label != 'Copiar código MUSIC2'"))
        let changed = updated.firstMatch.waitForExistence(timeout: 4)
        capture("CodigoJam", app)
        XCTAssertTrue(changed)
        app.buttons["Gestionar a Alex"].tap()
        app.buttons["Transferir control"].tap()
        app.buttons["Transferir"].tap()
        XCTAssertTrue(app.buttons["Salir de la Jam"].waitForExistence(timeout: 5))
        XCTAssertFalse(app.buttons["Cambiar código"].exists)
        XCTAssertFalse(app.buttons["Gestionar a Alex"].exists)
        app.buttons["Cola"].tap()
        XCTAssertFalse(app.buttons["Ordenar Horizonte"].exists)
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
        backFromEdge(app)
        XCTAssertTrue(app.buttons["Crear una"].waitForExistence(timeout: 4))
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
        XCTAssertTrue(app.buttons["playlist.transport"].waitForExistence(timeout: 4))
        capture("Playlist", app)
        app.navigationBars.buttons.firstMatch.tap()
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
