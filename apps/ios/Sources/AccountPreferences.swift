import SwiftUI
import PhotosUI
import ImageIO

struct ProfilePhoto {
    let large: Data
    let small: Data

    static func prepare(_ data: Data) throws -> Self {
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                kCGImageSourceCreateThumbnailFromImageAlways: true,
                kCGImageSourceCreateThumbnailWithTransform: true,
                kCGImageSourceThumbnailMaxPixelSize: 1024
              ] as CFDictionary) else { throw ClientError.image }
        let side = min(image.width, image.height)
        guard let square = image.cropping(to: CGRect(x: (image.width - side)/2, y: (image.height - side)/2,
                                                   width: side, height: side)) else { throw ClientError.image }
        func png(_ width: Int) throws -> Data {
            let size = min(side, width)
            guard let context = CGContext(data: nil, width: size, height: size, bitsPerComponent: 8, bytesPerRow: 0,
                                          space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue)
            else { throw ClientError.image }
            context.interpolationQuality = .high
            context.draw(square, in: CGRect(x: 0, y: 0, width: size, height: size))
            guard let output = context.makeImage(), let bytes = UIImage(cgImage: output).pngData(),
                  bytes.count < 2 * 1024 * 1024 else { throw ClientError.image }
            return bytes
        }
        return try Self(large: png(512), small: png(96))
    }
}

struct AccountDraft {
    var name: String
    var username: String
    var bio: String
    var photo: ProfilePhoto?
    var remove = false
    init(_ profile: Profile) {
        name = profile.display_name ?? ""
        username = profile.username ?? ""
        bio = profile.bio ?? ""
    }
    var handle: String { username.trimmingCharacters(in: .whitespacesAndNewlines).lowercased() }
    var cleanName: String { name.trimmingCharacters(in: .whitespacesAndNewlines) }
    var valid: Bool {
        handle.range(of: #"^[a-z0-9_]{3,24}$"#, options: .regularExpression) != nil &&
            cleanName.unicodeScalars.count <= 60 && bio.unicodeScalars.count <= 200
    }
}

struct AccountPreferences: View {
    @EnvironmentObject private var catalog: Catalog
    @State private var editing: Profile?
    @State private var password = false
    var body: some View {
        PreferenceGroup("Perfil") {
            HStack(spacing: 16) {
                Avatar(name: catalog.name, url: catalog.profile?.avatar_url, size: 72)
                VStack(alignment: .leading, spacing: 6) {
                    Text(catalog.name).font(.title3.bold())
                    if let username = catalog.profile?.username { Text("@\(username)").preferenceHint() }
                }
            }
            if let bio = catalog.profile?.bio, !bio.isEmpty { Text(bio) }
            if let profile = catalog.profile {
                Button("Editar perfil", systemImage: "pencil") { editing = profile }.buttonStyle(.bordered)
            } else if catalog.demo { Text("Sesión local de prueba").preferenceHint() }
            else { Button("Actualizar perfil") { Task { await catalog.refresh() } } }
        }
        .sheet(item: $editing) { ProfileEditor(profile: $0) }
        if !catalog.demo {
            PreferenceGroup("Información personal") {
                Text("Correo electrónico").font(.subheadline.bold())
                Text(catalog.client.email ?? "Sin conexión").textSelection(.enabled)
                Text("ID de usuario").font(.subheadline.bold())
                Text(catalog.owner).font(.caption.monospaced()).textSelection(.enabled)
                Button("Cambiar contraseña", systemImage: "key") { password = true }
                    .frame(minHeight: 44).disabled(catalog.client.email == nil)
            }.sheet(isPresented: $password) { PasswordEditor() }
            PreferenceLink(.privacy)
        }
    }
}

private struct ProfileEditor: View {
    @Environment(\.dismiss) private var dismiss
    @EnvironmentObject private var catalog: Catalog
    let profile: Profile
    @State private var draft: AccountDraft
    @State private var picked: PhotosPickerItem?
    @State private var saving = false
    @State private var preparing = false
    @State private var errorMessage: String?
    init(profile: Profile) {
        self.profile = profile
        _draft = State(initialValue: AccountDraft(profile))
    }
    var body: some View {
        NavigationStack {
            Form {
                Section {
                    HStack(spacing: 18) {
                        if let photo = draft.photo, let image = UIImage(data: photo.large) {
                            Image(uiImage: image).resizable().frame(width: 88, height: 88).clipShape(Circle())
                        } else {
                            Avatar(name: draft.name, url: draft.remove ? nil : profile.avatar_url, size: 88)
                        }
                        VStack(alignment: .leading, spacing: 14) {
                            PhotosPicker("Cambiar foto", selection: $picked, matching: .images)
                            if draft.photo != nil || (!draft.remove && profile.avatar_url != nil) {
                                Button("Eliminar foto", role: .destructive) {
                                    picked = nil
                                    draft.remove = true
                                    draft.photo = nil
                                }
                            }
                        }.buttonStyle(.borderless).disabled(preparing)
                    }
                    Text("Tu foto de perfil se guarda en un enlace público.").preferenceHint()
                }
                Section("Nombre de usuario") {
                    TextField("usuario", text: $draft.username).autocorrectionDisabled().textInputAutocapitalization(.never)
                    Text("De 3 a 24 letras, números o guiones bajos.").preferenceHint()
                }
                Section("Nombre para mostrar") { TextField("Hasta 60 caracteres", text: $draft.name) }
                Section("Biografía") {
                    TextField("Cuéntanos sobre ti", text: $draft.bio, axis: .vertical).lineLimit(2...5)
                    Text("\(draft.bio.unicodeScalars.count)/200").preferenceHint()
                }
                if let errorMessage { Text(errorMessage).foregroundStyle(RQ.danger) }
            }.disabled(saving).navigationTitle("Editar perfil").navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Cancelar") { dismiss() }.disabled(saving) }
                    ToolbarItem(placement: .confirmationAction) {
                        Button(saving ? "Guardando…" : "Guardar") {
                            saving = true
                            Task {
                                defer { saving = false }
                                do { try await catalog.saveAccount(draft, original: profile); dismiss() }
                                catch { errorMessage = (error as? ClientError ?? .connection).localizedDescription }
                            }
                        }.disabled(preparing || saving || !draft.valid || catalog.working)
                    }
                }
        }.interactiveDismissDisabled(saving)
            .task(id: picked) {
                guard let picked else { return }
                preparing = true
                defer { preparing = false }
                do {
                    guard let data = try await picked.loadTransferable(type: Data.self) else { throw ClientError.image }
                    let photo = try await Task.detached { try ProfilePhoto.prepare(data) }.value
                    try Task.checkCancellation()
                    draft.photo = photo
                    draft.remove = false
                    errorMessage = nil
                } catch { if !Task.isCancelled { errorMessage = ClientError.image.localizedDescription } }
            }
    }
}

private struct PasswordEditor: View {
    @EnvironmentObject private var catalog: Catalog
    @Environment(\.dismiss) private var dismiss
    @State private var current = ""
    @State private var new = ""
    @State private var confirmation = ""
    @State private var saving = false
    @State private var warning: String?
    var body: some View {
        NavigationStack {
            Form {
                SecureField("Contraseña actual", text: $current).textContentType(.password)
                SecureField("Nueva contraseña", text: $new).textContentType(.newPassword)
                SecureField("Repetir nueva contraseña", text: $confirmation).textContentType(.newPassword)
                Text("Usa al menos 8 caracteres y una contraseña distinta de la actual.").preferenceHint()
                if let warning { Text(warning).foregroundStyle(RQ.danger) }
                Button(saving ? "Guardando…" : "Actualizar contraseña") {
                    saving = true
                    Task {
                        defer { saving = false; current = ""; new = ""; confirmation = "" }
                        do {
                            try await catalog.client.changePassword(current: current, new: new, owner: catalog.owner)
                            dismiss()
                            catalog.message = "Contraseña actualizada."
                        } catch { warning = (error as? ClientError ?? .connection).localizedDescription }
                    }
                }.disabled(new != confirmation || new == current || new.count < 8 || current.isEmpty)
            }.disabled(saving).navigationTitle("Cambiar contraseña").navigationBarTitleDisplayMode(.inline)
                .toolbar { Button("Cancelar") { dismiss() }.disabled(saving) }
        }.interactiveDismissDisabled(saving)
    }
}
