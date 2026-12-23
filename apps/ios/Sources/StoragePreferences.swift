import SwiftUI

struct StoragePreferences: View {
    @EnvironmentObject private var catalog: Catalog
    @EnvironmentObject private var downloads: Downloads
    @AppStorage("ritmiq.wifiOnly") private var wifiOnly = false
    @State private var cache: Int64 = 0
    @State private var free: Int64?
    @State private var confirm = false
    @State private var busy = false
    @State private var notice = ""
    private var songs: Int64 { downloads.files.values.reduce(0, +) }
    private func size(_ bytes: Int64) -> String { bytes == 0 ? "0 KB" : ByteCountFormatter.string(fromByteCount: bytes, countStyle: .file) }
    private func update() async {
        cache = await Artwork.shared.diskUsage
        free = try? URL.applicationSupportDirectory.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey]).volumeAvailableCapacityForImportantUsage
    }
    var body: some View {
        PreferenceGroup("En este iPhone") {
            GeometryReader { box in
                Capsule().fill(cache > 0 ? Color.teal : RQ.raised)
                    .overlay(alignment: .leading) {
                        Rectangle().fill(RQ.accent).frame(width: box.size.width * CGFloat(songs) / CGFloat(max(1, songs + cache)))
                    }.clipShape(Capsule())
            }.frame(height: 10).accessibilityHidden(true)
            LabeledContent { Text(size(songs)) } label: { Label("Canciones", systemImage: "music.note").foregroundStyle(RQ.trackAccent) }
            LabeledContent { Text(size(cache)) } label: { Label("Carátulas", systemImage: "photo").foregroundStyle(.teal) }
            if let free { LabeledContent("Disponible", value: size(free)) }
            Button("Limpiar caché de carátulas") {
                Task { await Artwork.shared.clearCache(); await update(); notice = "Caché limpiada. Se conservan tus canciones." }
            }.disabled(busy)
            Text("Las portadas se volverán a cargar cuando las necesites.").preferenceHint()
        }.task { await update() }
        PreferenceGroup("Descargas") {
            Toggle("Descargar solo por Wi-Fi", isOn: $wifiOnly)
                .onChange(of: wifiOnly) { _, _ in downloads.preferencesChanged() }
            Text("Sin Wi-Fi, la cola espera hasta recuperar la conexión. La reproducción en streaming mantiene sus propios ajustes.").preferenceHint()
            NavigationLink("Gestionar canciones descargadas", value: Destination.downloads).frame(minHeight: 44)
            if !catalog.demo {
                Button("Eliminar todas las descargas", role: .destructive) { confirm = true }
                    .disabled(busy || !downloads.transfers.isEmpty || songs == 0)
                    .confirmationDialog("¿Eliminar \(downloads.files.count) descargas de esta cuenta?", isPresented: $confirm, titleVisibility: .visible) {
                        Button("Eliminar del iPhone", role: .destructive) {
                            busy = true
                            Task {
                                defer { busy = false }
                                do { try await downloads.removeAll(for: catalog.owner); notice = "Descargas eliminadas." }
                                catch { notice = "No se pudieron eliminar todas las descargas." }
                                await update()
                            }
                        }
                    } message: { Text("Tu biblioteca y tus playlists se conservarán.") }
            }
            if !notice.isEmpty { Text(notice).preferenceHint() }
        }
        if !catalog.demo {
            PreferenceGroup("Sincronización") {
                LabeledContent("Escuchas pendientes", value: "\(catalog.streaks.pendingCount)")
                Button(catalog.working ? "Actualizando…" : "Actualizar biblioteca", systemImage: "arrow.clockwise") {
                    Task { await catalog.refresh() }
                }.disabled(catalog.working)
                if catalog.offline { Text("Sin conexión. Se conserva la biblioteca local.").preferenceHint() }
            }
        }
    }
}
