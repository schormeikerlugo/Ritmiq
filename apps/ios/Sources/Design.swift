import SwiftUI

// packages/ui/src/styles/tokens.css. Dynamic UIKit colors also resolve in sheets.
extension Color {
    init(rgb: Int, light: Int? = nil) {
        self.init(uiColor: UIColor { traits in
            let value = traits.userInterfaceStyle == .light ? light ?? rgb : rgb
            return UIColor(red: CGFloat(value >> 16) / 255, green: CGFloat(value >> 8 & 255) / 255,
                           blue: CGFloat(value & 255) / 255, alpha: 1)
        })
    }
}

enum RQ {
    static let base = Color(rgb: 0x0a0a0c, light: 0xf7f7f8)
    static let nav = Color(rgb: 0x131318, light: 0xffffff)
    static let card = Color(rgb: 0x1c1c24, light: 0xefeff2)
    static let raised = Color(rgb: 0x262630, light: 0xe3e3e8)
    static let surface = Color(rgb: 0x1a1a22, light: 0xffffff)
    static let border = Color(rgb: 0x2a2a35, light: 0xd8d8de)
    static let text = Color(rgb: 0xececf1, light: 0x161618)
    static let muted = Color(rgb: 0xa8a8b3, light: 0x4a4a55)
    static let subtle = Color(rgb: 0x6e6e7a, light: 0x8a8a92)
    static let accent = Color(rgb: 0x7c5cff)
    static let hover = Color(rgb: 0x9277ff)
    static let trackAccent = Color(rgb: 0xa18aff, light: 0x5634cf)
    static let danger = Color(rgb: 0xff5d6c)
    static let success = Color(rgb: 0x3ddc97)
    static let warning = Color(rgb: 0xffb547)
    static let cover = LinearGradient(colors: [accent, Color(rgb: 0x5cd0ff)], startPoint: .topLeading, endPoint: .bottomTrailing)
}

enum Theme: String, CaseIterable {
    case light = "Claro", dark = "Oscuro", auto = "Sistema"
    var scheme: ColorScheme? { self == .auto ? nil : self == .dark ? .dark : .light }
}

struct Icon: View {
    let name: String
    let size: CGFloat
    init(_ name: String, _ size: CGFloat = 20, filled: Bool = false) {
        self.name = "rq" + name + (filled ? "Fill" : "")
        self.size = size
    }
    var body: some View {
        Image(name).renderingMode(.template).resizable().scaledToFit()
            .frame(width: size, height: size).accessibilityHidden(true)
    }
}

struct PressStyle: ButtonStyle {
    @Environment(\.motion) private var motion
    var scale: CGFloat = 0.96
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.scaleEffect(configuration.isPressed && motion.effects ? scale : 1)
            .opacity(configuration.isPressed ? 0.8 : 1)
            .animation(motion.standard(configuration.isPressed ? 0.08 : 0.12), value: configuration.isPressed)
    }
}

struct FilterChips: View {
    @Environment(\.motion) private var motion
    let labels: [String]
    @Binding var selected: String
    var social = false
    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                ForEach(labels, id: \.self) { label in
                    let active = selected == label
                    Button { selected = label } label: {
                        Text(label).font(.system(size: social ? 14 : 13, weight: active ? .semibold : .medium))
                            .padding(.horizontal, social ? 16 : 14).frame(height: 34)
                            .foregroundStyle(active ? (social ? Color.white : RQ.base) : (social ? RQ.muted : RQ.text))
                            .background(active ? (social ? RQ.accent : RQ.text) : (social ? .clear : RQ.card), in: Capsule())
                            .animation(motion.standard(0.12), value: active)
                            .frame(minHeight: 44).contentShape(Rectangle())
                    }.buttonStyle(PressStyle()).accessibilityAddTraits(active ? .isSelected : [])
                        .accessibilityIdentifier(social ? "friends.\(label)" : label)
                }
            }
        }
    }
}

struct SearchBox: View {
    @Binding var text: String
    var prompt = "¿Qué quieres escuchar?"
    var submit: () -> Void = {}
    var body: some View {
        HStack(spacing: 10) {
            Icon("Search", 18).foregroundStyle(RQ.muted)
            TextField(prompt, text: $text).font(.system(size: 16)).submitLabel(.search)
                .autocorrectionDisabled().onSubmit(submit)
            if !text.isEmpty {
                Button { text = "" } label: { Icon("X", 18).frame(width: 32, height: 44) }.accessibilityLabel("Borrar")
            }
        }.padding(.horizontal, 12).frame(height: 46).background(RQ.card, in: .rect(cornerRadius: 8))
            .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(RQ.border))
    }
}

struct Art: View {
    let url: String?
    var icon = "Music"
    var pixels = 180
    var radius: CGFloat = 4
    var colorful = false
    var square = true
    var vinyl: Bool? = nil
    var fade = false
    var alignTop = false
    @Environment(\.motion) private var motion
    @State private var artwork: UIImage?
    @ViewBuilder private var backdrop: some View {
        if square { Rectangle().fill(RQ.card).aspectRatio(1, contentMode: .fit) }
        else { Rectangle().fill(RQ.card) }
    }
    var body: some View {
        backdrop
            .overlay(alignment: alignTop ? .top : .center) {
                if let artwork, let vinyl {
                    Vinyl(image: artwork, spinning: vinyl && motion.loops && motion.vinyl)
                } else if let artwork { Image(uiImage: artwork).resizable().scaledToFill() }
                else {
                    if colorful { RQ.cover }
                    else if icon == "Heart" {
                        LinearGradient(colors: [RQ.accent, RQ.hover], startPoint: .topLeading, endPoint: .bottomTrailing)
                    }
                    GeometryReader { geo in
                        Icon(icon, min(64, geo.size.width * 0.46), filled: icon == "Heart")
                            .foregroundStyle(colorful || icon == "Heart" ? .white : RQ.subtle)
                            .frame(maxWidth: .infinity, maxHeight: .infinity)
                    }
                }
            }
            .clipShape(.rect(cornerRadius: vinyl != nil && artwork != nil ? 20 : radius)).accessibilityHidden(true)
            .task(id: url) {
                artwork = nil
                let result = await Artwork.shared.image(url, pixels: pixels)
                guard !Task.isCancelled else { return }
                if fade { withAnimation(motion.standard(0.32)) { artwork = result } }
                else { artwork = result }
            }
    }
}

struct Avatar: View {
    let name: String
    let url: String?
    let size: CGFloat
    var body: some View {
        Group {
            if let url { Art(url: url, icon: "User", colorful: true) }
            else {
                Circle().fill(RQ.accent).overlay {
                    Text(String(name.prefix(1)).uppercased()).font(.system(size: size * 0.45, weight: .bold)).foregroundStyle(.white)
                }
            }
        }.frame(width: size, height: size).clipShape(Circle()).accessibilityHidden(true)
    }
}
