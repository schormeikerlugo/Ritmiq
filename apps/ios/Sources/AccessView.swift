import SwiftUI

struct AccessView: View {
    enum Mode: String {
        case login = "Entrar", signup = "Crear cuenta", recover = "Enviar enlace"
        var title: String {
            switch self {
            case .login: "Bienvenido de vuelta"
            case .signup: "Crea tu cuenta"
            case .recover: "Recupera tu contraseña"
            }
        }
        var subtitle: String {
            switch self {
            case .login: "Inicia sesión para seguir escuchando."
            case .signup: "Únete y descubre música con tus amigos."
            case .recover: "Te enviaremos un enlace para restablecer tu contraseña."
            }
        }
    }

    let client: Client
    @Binding var failure: String?
    let open: (Library, String) -> Void
    @State private var mode = Mode.login
    @State private var busy = false
    @State private var email = ""
    @State private var password = ""
    @State private var username = ""
    @State private var name = ""
    @State private var info: String?
    @Environment(\.motion) private var motion

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 18) {
                VStack(spacing: 20) {
                    Image("RitmiqLogo").renderingMode(.original).resizable().scaledToFit()
                        .frame(width: 170, height: 64).accessibilityLabel("Ritmiq")
                    TimelineView(.animation(minimumInterval: 1.0 / 24, paused: !motion.loops)) { context in
                        let t = motion.loops ? context.date.timeIntervalSinceReferenceDate : 0
                        LinearGradient(colors: [RQ.accent, Color(rgb: 0x5cd0ff), Color(rgb: 0xff5d8f), RQ.success],
                                       startPoint: .leading, endPoint: .trailing)
                            .mask {
                                HStack(spacing: 2) {
                                    ForEach(0..<32, id: \.self) { i in
                                        let x = Double(i)
                                        let h = abs(sin(x * 0.6) * cos(x * 1.2 + t * 1.4))
                                        Capsule().frame(height: 8 + 36 * h)
                                    }
                                }
                            }
                    }.frame(width: 250, height: 48).accessibilityHidden(true)
                }.frame(maxWidth: .infinity).frame(height: 206)
                    .background(RadialGradient(colors: [RQ.accent.opacity(0.20), .clear], center: .center, startRadius: 0, endRadius: 175))
                VStack(alignment: .leading, spacing: 8) {
                    Text(mode.title).font(.system(size: 26, weight: .bold))
                    Text(mode.subtitle).font(.subheadline).foregroundStyle(RQ.muted)
                }
                if let failure { Text(failure).font(.subheadline).foregroundStyle(RQ.danger) }
                if let info { Text(info).font(.subheadline).foregroundStyle(RQ.success) }
                if client.configured { form }
                if mode == .login {
                    Divider()
                    Button {
                        password = ""
                        open(.demo, "demo")
                    } label: {
                        Label("Probar con tres pistas locales", systemImage: "play.circle").frame(maxWidth: .infinity)
                    }.foregroundStyle(RQ.muted).font(.subheadline)
                }
            }.padding(.horizontal, 24).padding(.bottom, 28).disabled(busy)
                .animation(motion.standard(), value: mode)
        }.scrollDismissesKeyboard(.interactively)
            .simultaneousGesture(DragGesture(minimumDistance: 16).onEnded { value in
                guard mode != .login, !busy, value.startLocation.x <= 22,
                      value.translation.width > 80, value.translation.width > abs(value.translation.height) * 2 else { return }
                change(.login)
            })
    }

    @ViewBuilder private var form: some View {
        field("Correo electrónico", "envelope") {
            TextField("tu@correo.com", text: $email).keyboardType(.emailAddress).textContentType(.emailAddress)
        }
        if mode == .signup {
            field("Nombre de usuario", "at") { TextField("usuario", text: $username).textContentType(.username) }
            field("Nombre", "person") { TextField("Opcional", text: $name).textContentType(.name) }
        }
        if mode != .recover {
            field("Contraseña", "lock") {
                SecureField("Contraseña", text: $password).textContentType(mode == .signup ? .newPassword : .password)
            }
        }
        if mode == .login {
            Button("¿Olvidaste tu contraseña?") { change(.recover) }
                .frame(maxWidth: .infinity, alignment: .trailing).font(.subheadline).foregroundStyle(RQ.hover)
        }
        Button { Task { await submit() } } label: {
            Group {
                if busy { ProgressView().tint(.white) }
                else { Text(mode.rawValue).font(.headline) }
            }.frame(maxWidth: .infinity).frame(height: 50).foregroundStyle(.white)
                .background(RQ.accent, in: .rect(cornerRadius: 8))
        }.buttonStyle(PressStyle()).disabled(email.isEmpty || (mode != .recover && password.isEmpty))
        HStack {
            if mode == .login { Text("¿No tienes cuenta?").foregroundStyle(RQ.muted) }
            Button(mode == .login ? "Crear una" : "Volver al inicio de sesión") {
                change(mode == .login ? .signup : .login)
            }.foregroundStyle(RQ.hover)
        }.font(.subheadline).frame(maxWidth: .infinity)
        if mode == .login && client.owner != nil {
            Button("Reintentar con mi cuenta") { Task { await submit(restore: true) } }
        }
    }
    private func field<Content: View>(_ title: String, _ symbol: String, @ViewBuilder content: () -> Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(title).font(.subheadline.weight(.medium))
            HStack {
                Image(systemName: symbol).frame(width: 24).foregroundStyle(RQ.muted)
                content().textInputAutocapitalization(.never).autocorrectionDisabled()
            }.padding(.horizontal, 12).frame(height: 48).background(RQ.nav, in: .rect(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(RQ.border))
        }
    }
    private func change(_ next: Mode) {
        mode = next
        password = ""
        failure = nil
        info = nil
    }
    @MainActor private func submit(restore: Bool = false) async {
        guard !busy else { return }
        let address = email.trimmingCharacters(in: .whitespacesAndNewlines)
        info = nil
        failure = nil
        guard restore || address.range(of: #"^[^@\s]+@[^@\s]+\.[^@\s]+$"#, options: .regularExpression) != nil
        else { failure = "Revisa tu correo electrónico."; return }
        busy = true
        defer { busy = false }
        do {
            switch mode {
            case .login:
                let music = try await client.connect(email: restore ? nil : address, password: password)
                guard let owner = client.owner else { throw ClientError.login }
                password = ""
                open(music, owner)
            case .signup:
                let handle = username.lowercased().trimmingCharacters(in: .whitespacesAndNewlines)
                guard handle.range(of: "^[a-z0-9_]{3,24}$", options: .regularExpression) != nil else {
                    failure = "Usa de 3 a 24 letras, números o guiones bajos para tu usuario."; return
                }
                guard password.count >= 8 else { failure = "Usa al menos 8 caracteres para la contraseña."; return }
                try await client.register(address, password: password, username: handle,
                                          name: name.trimmingCharacters(in: .whitespacesAndNewlines))
                change(.login)
                info = "Revisa tu correo para confirmar la cuenta y vuelve aquí para entrar."
            case .recover:
                try await client.recover(address)
                change(.login)
                info = "Si existe una cuenta, recibirás un enlace por correo. Ábrelo para cambiar la contraseña."
            }
        } catch { failure = (error as? ClientError ?? .connection).localizedDescription }
    }
}
