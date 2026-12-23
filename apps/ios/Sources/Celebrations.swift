import SwiftUI

extension Celebration {
    var symbol: String {
        switch variant {
        case .daily: value < 30 ? "Flame" : "Sparkles"
        case .spark: "Flame"
        case .bloom: "Star"
        case .fanfare: "Trophy"
        case .legend: "Crown"
        case .hours: "Headphones"
        }
    }

    var tint: Color {
        switch variant {
        case .spark: Color(rgb: 0xff9528)
        case .bloom: Color(rgb: 0xd8e6ff, light: 0x5676ac)
        case .fanfare: Color(rgb: 0xffd700, light: 0xba8200)
        case .legend: Color(rgb: 0xffe5a8, light: 0xb47c12)
        case .hours: Color(rgb: 0x6cc9ff, light: 0x237fb3)
        case .daily:
            switch value {
            case 1: Color(rgb: 0xffb070)
            case 2..<7: Color(rgb: 0xff9528)
            case 7..<30: Color(rgb: 0xff7028)
            case 30..<100: Color(rgb: 0xff70d8)
            case 100..<365: Color(rgb: 0xffc940)
            default: Color(rgb: 0xe8f0ff)
            }
        }
    }

    var colors: [Color] {
        let pair: (Int, Int) = switch variant {
        case .spark: (0x1c120a, 0x28180e)
        case .bloom: (0x141824, 0x262c3c)
        case .fanfare: (0x1c1608, 0x30240e)
        case .legend: (0x392659, 0x161028)
        case .hours: (0x0a1626, 0x102038)
        case .daily: (0x141418, 0x1e1c24)
        }
        return [Color(rgb: pair.0), Color(rgb: pair.1)]
    }

    func message(current: Int) -> (String, String) {
        switch kind {
        case .daily(let day):
            let hash = day.utf8.reduce(Int32(0)) { ($0 &* 31) &+ Int32($1) }
            let texts: [String]
            switch value {
            case 1: texts = ["Una canción hoy, un hábito mañana.", "Hoy empieza tu nueva racha.", "La música te esperaba."]
            case 2..<7: texts = ["Vas tomando ritmo. Sigue así.", "La constancia es tu mejor playlist.", "Cada día cuenta. Mañana sumas otro."]
            case 7..<30: texts = ["Tu racha sigue creciendo.", "La música es parte de tu día.", "Una semana ya quedó atrás. ¡Sigue así!"]
            case 30..<100: texts = ["Tu racha florece.", "Cada día es una nota en tu sinfonía.", "Un mes es solo el comienzo."]
            case 100..<365: texts = ["Sigues escribiendo tu historia musical.", "Tu pasión por la música es ejemplar.", "Más de tres meses a tu ritmo."]
            default: texts = ["Eres una leyenda de Ritmiq.", "La música es tu lenguaje diario.", "Cada nota cuenta. Y has contado muchas."]
            }
            return (value == 1 ? "¡Primer día!" : "¡Día \(value) de racha!", texts[Int(hash.magnitude) % texts.count])
        case .hours:
            return (value == 1 ? "¡Tu primera hora!" : "¡\(value) horas!", "De música escuchada en Ritmiq.")
        case .welcome:
            if current > 0 {
                return (current == 1 ? "¡Un día de racha!" : "¡\(current) días seguidos!", "Trofeo de \(value) días · Tu música te espera.")
            }
            return ("Trofeo de \(value) días", "Vuelve a escuchar música para retomar tu racha.")
        case .milestone, .replay:
            let title = [3: "¡Tres días!", 7: "¡Primera semana!", 14: "¡Dos semanas!", 30: "¡Un mes completo!",
                         365: "¡Un año entero!", 730: "¡Dos años!"][value] ?? "¡\(value) días!"
            return (title, "\(value) días seguidos escuchando música en Ritmiq.")
        }
    }
}

struct CelebrationLayer: View {
    @ObservedObject var store: StreakStore
    @Environment(\.motion) private var motion
    private var reduce: Bool { motion.reduced }
    @Environment(\.scenePhase) private var phase
    @State private var entered = false
    var body: some View {
        ZStack {
            if let item = store.notice {
                let daily = item.variant == .daily
                let message = item.message(current: store.status(Date()).days)
                if !daily {
                    Color.black.opacity(entered ? 0.53 : 0).ignoresSafeArea()
                        .onTapGesture { store.dismiss(item.id) }.accessibilityHidden(true)
                }
                if motion.loops && [.fanfare, .legend, .bloom].contains(item.variant) {
                    TrophyParticles(item: item).ignoresSafeArea().allowsHitTesting(false)
                }
                Group {
                    if item.variant == .legend {
                        VStack(spacing: 18) {
                            BadgeIcon(item: item, size: 92)
                            Text(message.0).font(.title.bold()).foregroundStyle(item.tint)
                            Text(message.1).font(.body)
                            Button("Continuar") { store.dismiss(item.id) }
                                .font(.headline).padding(.horizontal, 28).frame(height: 46)
                                .foregroundStyle(.black).background(item.tint, in: Capsule())
                                .accessibilityIdentifier("celebration.close")
                        }.multilineTextAlignment(.center).padding(32)
                    } else {
                        HStack(spacing: 12) {
                            BadgeIcon(item: item, size: daily ? 42 : 46)
                            VStack(alignment: .leading, spacing: 4) {
                                Text(message.0).font(.system(size: daily ? 14 : 17, weight: .bold))
                                Text(message.1).font(.system(size: daily ? 12 : 13)).foregroundStyle(.white.opacity(0.78))
                            }.fixedSize(horizontal: false, vertical: true)
                            Spacer(minLength: 0)
                            Button { store.dismiss(item.id) } label: {
                                Icon("X", 16).frame(width: 28, height: 28)
                                    .background(.white.opacity(0.08), in: .rect(cornerRadius: 8))
                                    .frame(width: 44, height: 44).contentShape(Rectangle())
                            }.accessibilityLabel("Cerrar celebración").accessibilityIdentifier("celebration.close")
                        }.padding(.leading, 16).padding(.trailing, 6).padding(.vertical, 14)
                    }
                }
                .foregroundStyle(.white)
                .background(LinearGradient(colors: item.colors, startPoint: .topLeading, endPoint: .bottomTrailing),
                            in: .rect(cornerRadius: item.variant == .legend ? 28 : 18))
                .overlay(RoundedRectangle(cornerRadius: item.variant == .legend ? 28 : 18).strokeBorder(item.tint.opacity(0.5)))
                .shadow(color: item.tint.opacity(0.24), radius: 20)
                .frame(maxWidth: 430).padding(.horizontal, 16)
                .scaleEffect(reduce || entered ? 1 : 0.72)
                .offset(y: reduce || entered ? 0 : daily ? -70 : 25)
                .opacity(entered ? 1 : 0)
                .padding(.top, daily ? 28 : 0)
                .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: daily ? .top : .center)
                .accessibilityElement(children: .contain)
                .accessibilityAddTraits(daily ? [] : .isModal)
                .id(item.id)
            }
        }
        .allowsHitTesting(store.notice != nil)
        .task(id: phase == .active ? store.notice?.id : nil) {
            guard phase == .active, let item = store.notice else { return }
            entered = false
            await Task.yield()
            guard !Task.isCancelled else { return }
            withAnimation(reduce ? .linear(duration: 0.1) : .spring(duration: 0.43, bounce: 0.32)) { entered = true }
            let message = item.message(current: store.status(Date()).days)
            UIAccessibility.post(notification: .announcement, argument: "\(message.0) \(message.1)")
            guard let duration = item.duration else { return }
            do {
                try await Task.sleep(for: .seconds(duration))
                withAnimation(.easeOut(duration: 0.16)) { entered = false }
                try await Task.sleep(for: .milliseconds(180))
                store.dismiss(item.id)
            } catch {}
        }
    }
}

private struct BadgeIcon: View {
    let item: Celebration
    let size: CGFloat
    @Environment(\.motion) private var motion
    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 24, paused: !motion.loops)) { tick in
            let t = motion.loops ? tick.date.timeIntervalSinceReferenceDate : 0
            ZStack {
                Circle().fill(item.tint.opacity(0.2)).shadow(color: item.tint, radius: 12)
                Icon(item.symbol, size * 0.58, filled: item.variant != .hours)
                    .foregroundStyle(item.tint).scaleEffect(1 + 0.08 * sin(t * 5))
                    .shadow(color: item.tint.opacity(0.6), radius: 6)
                if motion.loops {
                    ForEach(0..<8, id: \.self) { i in
                        let u = (t / 1.6 + Double(i) / 8).truncatingRemainder(dividingBy: 1)
                        let a = Double(i) * 2.4 + u
                        let radius = size * (0.32 + u * 0.56)
                        Group {
                            if item.variant == .hours { Text("♪").font(.caption.bold()) }
                            else { Circle().frame(width: 3, height: 3) }
                        }.foregroundStyle(item.tint).offset(x: cos(a) * radius, y: sin(a) * radius)
                            .opacity(sin(u * .pi))
                    }
                }
            }
        }.frame(width: size, height: size).accessibilityHidden(true)
    }
}

private struct TrophyParticles: View {
    let item: Celebration
    var body: some View {
        TimelineView(.animation(minimumInterval: 1.0 / 24)) { tick in
            Canvas { context, size in
                let t = tick.date.timeIntervalSinceReferenceDate
                let colors = [item.tint, .white, RQ.hover, RQ.warning]
                for i in 0..<44 {
                    let k = Double(i)
                    let u = (t / (2.5 + k.truncatingRemainder(dividingBy: 4)) + k * 0.618).truncatingRemainder(dividingBy: 1)
                    let angle = k * 2.4 + u * 2
                    let radius = size.width * (0.2 + u * 0.42)
                    let falling = item.variant == .fanfare
                    let x = falling ? size.width * (k / 44) + sin(angle) * 24 : size.width / 2 + cos(angle) * radius
                    let y = falling ? u * size.height : size.height / 2 + sin(angle) * radius
                    var particle = context
                    particle.opacity = sin(u * .pi)
                    particle.translateBy(x: x, y: y)
                    particle.rotate(by: .radians(angle * 4))
                    let rect = CGRect(x: -2, y: -3, width: 4, height: falling ? 10 : 5)
                    particle.fill(Path(roundedRect: rect, cornerRadius: 1), with: .color(colors[i % colors.count]))
                }
            }
        }.accessibilityHidden(true)
    }
}
