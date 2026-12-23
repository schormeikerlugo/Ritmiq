import SwiftUI

struct SoundSettings: Codable, Equatable {
    static let presets: [(String, [Double])] = [
        ("Plano", [0,0,0,0,0,0]), ("Bass", [6,4,2,0,-1,0]), ("Voz", [-2,-1,1,3,2,0]),
        ("Rock", [4,3,0,1,3,4]), ("Pop", [-1,2,4,4,2,-1]), ("Clásico", [4,3,0,0,2,3]),
        ("Electro", [5,3,0,1,3,5])
    ]
    var enabled = false
    var gains = presets[0].1
    var normalize = false
    var fade = 0.0
    var seamless = true
    var preset: String { Self.presets.first { $0.1 == gains }?.0 ?? "Personalizado" }
    var processing: Bool { normalize || (enabled && gains.contains { $0 != 0 }) }
    static let key = "ritmiq.sound.v1"
    static func read() -> Self {
        guard let data = UserDefaults.standard.data(forKey: key),
              let result = try? JSONDecoder().decode(Self.self, from: data),
              result.gains.count == 6, result.gains.allSatisfy({ (-12...12).contains($0) }),
              (0...8).contains(result.fade) else { return Self() }
        return result
    }
}

struct AudioPreferences: View {
    @EnvironmentObject private var player: Player
    var body: some View {
        PreferenceGroup("Transición entre canciones") {
            LabeledContent("Crossfade", value: player.sound.fade == 0 ? "Desactivado" : "\(player.sound.fade.formatted()) s")
            Slider(value: $player.sound.fade, in: 0...8, step: 0.5).accessibilityLabel("Crossfade")
                .accessibilityValue("\(player.sound.fade.formatted()) segundos")
            Toggle("Reproducción sin pausas", isOn: $player.sound.seamless).disabled(player.sound.fade > 0)
            Text("Entre canciones descargadas, el fundido mezcla el final de una pista con el inicio de la siguiente, también al saltar. Con el fundido a cero, se puede preparar la siguiente pista sin pausa. En una Jam se respeta el cambio sincronizado.").preferenceHint()
        }
        PreferenceGroup("Sonido") {
            Toggle("Normalizar volumen", isOn: $player.sound.normalize)
            Text("Ajusta suavemente el nivel mientras escuchas para reducir las diferencias de volumen.").preferenceHint()
            PreferenceLink(.equalizer, value: player.sound.enabled ? player.sound.preset : "Desactivado")
            Text("Los ajustes se aplican al audio compatible de este iPhone. No modifican el sonido de la TV.").preferenceHint()
        }
        PreferenceGroup("Temporizador para dormir") {
            if let date = player.sleepUntil {
                HStack { Text("Pausa en"); Spacer(); Text(date, style: .timer).monospacedDigit() }
                Button("Cancelar temporizador") { player.setSleepTimer(nil) }
            } else {
                Menu("Pausar después de…", systemImage: "moon") {
                    ForEach([5, 10, 15, 30, 45, 60, 90], id: \.self) { minutes in
                        Button("\(minutes) min") { player.setSleepTimer(minutes * 60) }
                    }
                }.frame(minHeight: 44).disabled(player.jam?.room != nil)
            }
            Text("Solo para reproducción personal. Al entrar en una Jam se cancela el temporizador.").preferenceHint()
        }
    }
}

struct EqualizerPreferences: View {
    @EnvironmentObject private var player: Player
    private let labels = ["60", "170", "400", "1 k", "3,5 k", "10 k"]
    private func adjust(_ index: Int, _ value: Double) {
        player.sound.gains[index] = min(12, max(-12, (value * 2).rounded() / 2))
    }
    var body: some View {
        PreferenceGroup("Sonido en este iPhone") {
            Toggle("Activar ecualizador", isOn: $player.sound.enabled)
            Menu {
                ForEach(SoundSettings.presets, id: \.0) { name, gains in
                    Button(name) {
                        player.sound.gains = gains
                        player.sound.enabled = true
                    }
                }
            } label: {
                HStack { Text("Perfil"); Spacer(); Text(player.sound.preset); Image(systemName: "chevron.up.chevron.down") }
                    .foregroundStyle(RQ.trackAccent).frame(minHeight: 44)
            }
        }
        PreferenceGroup("Frecuencias · Hz") {
            GeometryReader { box in
                let width = box.size.width / 6
                let height: CGFloat = 192
                let levels = player.sound.gains.map { CGFloat(12 - $0) * height / 24 }
                ZStack(alignment: .topLeading) {
                    ForEach(0..<5) { row in
                        Rectangle().fill(row == 2 ? RQ.muted : RQ.border).frame(height: 1).offset(y: CGFloat(row)*height/4)
                    }
                    Path { path in
                        for i in 0..<6 {
                            let point = CGPoint(x: width * (CGFloat(i)+0.5), y: levels[i])
                            if i == 0 { path.move(to: point) }
                            else { path.addLine(to: point) }
                        }
                    }.stroke(RQ.accent, style: StrokeStyle(lineWidth: 2, lineJoin: .round))
                    HStack(spacing: 0) {
                        ForEach(0..<6, id: \.self) { i in
                            ZStack(alignment: .top) {
                                Capsule().fill(RQ.raised).frame(width: 4, height: height)
                                Circle().fill(RQ.trackAccent).frame(width: 19, height: 19)
                                    .overlay(Circle().stroke(RQ.nav, lineWidth: 2)).offset(y: levels[i]-9.5)
                            }.frame(width: width, height: height).contentShape(Rectangle())
                                .gesture(DragGesture(minimumDistance: 0).onChanged { drag in
                                    adjust(i, 12 - Double(drag.location.y/height)*24)
                                })
                                .accessibilityElement().accessibilityLabel("\(labels[i]) Hz")
                                .accessibilityValue("\(player.sound.gains[i].formatted()) dB")
                                .accessibilityAdjustableAction { action in
                                    adjust(i, player.sound.gains[i] + (action == .increment ? 0.5 : -0.5))
                                }
                        }
                    }
                }
            }.frame(height: 192).padding(.vertical, 14)
            HStack(spacing: 0) {
                ForEach(0..<6, id: \.self) { i in
                    VStack(spacing: 6) {
                        Text(labels[i]).foregroundStyle(RQ.muted)
                        Text(player.sound.gains[i].formatted()).monospacedDigit().bold()
                    }.frame(maxWidth: .infinity)
                }
            }.font(.caption).accessibilityHidden(true)
            Text("Desliza cada banda de −12 a +12 dB. Los cambios se guardan incluso con el ecualizador desactivado.").preferenceHint()
            Button("Restablecer a plano") { player.sound.gains = SoundSettings.presets[0].1 }.frame(minHeight: 44)
        }
    }
}
