import SwiftUI

struct HomeStats: View {
    @ObservedObject var store: StreakStore
    @State private var confirm: RepairOffer?
    @State private var countingDown = false
    @Environment(\.dynamicTypeSize) private var type

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            TimelineView(.periodic(from: .now, by: countingDown ? 1 : 30)) { tick in
                let state = store.status(tick.date)
                let minutes = store.minutes
                let hours = minutes / 60
                let columns = [GridItem(.adaptive(minimum: type.isAccessibilitySize ? 290 : 175), spacing: 8)]
                LazyVGrid(columns: columns, spacing: 8) {
                    stat(label: "Este mes", value: hours > 0 ? hours : minutes,
                         unit: hours > 0 ? (hours == 1 ? "hora" : "horas") : (minutes == 1 ? "minuto" : "minutos"),
                         detail: hours > 0 ? "y \(minutes % 60) min" : "de música", phase: nil)
                    stat(label: state.label, value: state.days, unit: state.days == 1 ? "día" : "días",
                         detail: state.detail, phase: state.phase)
                }
                .onChange(of: state.phase, initial: true) { _, phase in countingDown = phase == .lastHour }
            }
            if store.offline || store.pendingCount > 0 {
                Button { store.refresh() } label: {
                    Label(store.offline ? "Actividad sin sincronizar · Reintentar" : "Sincronizando actividad…",
                          systemImage: store.offline ? "wifi.slash" : "arrow.triangle.2.circlepath")
                        .font(.caption).foregroundStyle(RQ.muted)
                }
            }
            if let offer = store.offer, let cost = offer.cost, offer.available || offer.reason == "not_enough" {
                VStack(alignment: .leading, spacing: 6) {
                    HStack {
                        Text(offer.available ? "Recupera tu racha de \(offer.restored_streak ?? 0) días" : "Intentos insuficientes")
                            .font(.subheadline.bold())
                        Spacer()
                        if offer.available {
                            Button(store.repairing ? "Recuperando…" : "Recuperar") { confirm = offer }
                                .font(.caption.bold()).foregroundStyle(.white).padding(.horizontal, 12).frame(height: 36)
                                .background(RQ.accent, in: Capsule()).disabled(store.repairing)
                        }
                    }
                    Text("Coste: \(cost) \(cost == 1 ? "intento" : "intentos"). Te quedan \(offer.remaining) de \(offer.monthly_limit) este mes.")
                    if let day = offer.deadline { Text("Hasta el \(day).") }
                }.font(.caption).padding(12).background(RQ.warning.opacity(0.1), in: .rect(cornerRadius: 12))
            }
        }
        .alert("Recuperar racha", isPresented: Binding(get: { confirm != nil }, set: { if !$0 { confirm = nil } }),
               presenting: confirm) { offer in
            Button("Cancelar", role: .cancel) {}
            Button("Recuperar") { store.repair(offer) }
        } message: { offer in
            Text("Se usarán \(offer.cost ?? 0) de tus \(offer.remaining) intentos para recuperar: \(offer.missed_days?.joined(separator: ", ") ?? "").")
        }
        .alert("Actividad", isPresented: Binding(get: { store.warning != nil }, set: { if !$0 { store.warning = nil } })) {
            Button("Aceptar") { store.warning = nil }
        } message: { Text(store.warning ?? "") }
    }

    private func stat(label: String, value: Int, unit: String, detail: String, phase: StreakStatus.Phase?) -> some View {
        let urgent = phase == .lastHour || phase == .urgent || phase == .danger
        return NavigationLink(value: Destination.stats) {
            HStack(spacing: 12) {
                ActivityIcon(phase: phase)
                VStack(alignment: .leading, spacing: 3) {
                    Text(label.uppercased()).font(.system(size: 10.5, weight: .semibold)).tracking(0.45)
                        .foregroundStyle(urgent ? RQ.warning : RQ.muted).lineLimit(2).minimumScaleFactor(0.85)
                    HStack(alignment: .firstTextBaseline, spacing: 4) {
                        Text("\(value)").font(.system(size: 22, weight: .bold)).contentTransition(.numericText())
                        Text(unit).font(.system(size: 13, weight: .medium)).foregroundStyle(RQ.muted)
                    }.lineLimit(1).minimumScaleFactor(0.8)
                    Text(detail).font(.system(size: phase == .lastHour ? 13 : 11).monospacedDigit())
                        .foregroundStyle(phase == .lastHour ? RQ.danger : RQ.muted).lineLimit(1).minimumScaleFactor(0.75)
                }.frame(maxWidth: .infinity, minHeight: 65, alignment: .leading)
            }
            .padding(.horizontal, 14).padding(.vertical, 12)
            .background { ActivityCardBackground(phase: phase) }
        }.buttonStyle(PressStyle()).accessibilityLabel("\(label), \(value) \(unit), \(detail)")
            .accessibilityIdentifier(phase == nil ? "stats.hours" : "stats.streak")
    }
}

private struct ActivityCardBackground: View {
    let phase: StreakStatus.Phase?
    @Environment(\.colorScheme) private var scheme

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: 14, style: .continuous)
        if phase == nil || phase == .fulfilled {
            let dark = scheme == .dark
            let glow = phase == nil ? RQ.accent : Color(rgb: 0xff791e, light: 0xef6c12)
            let edge = phase == nil && dark ? RQ.hover : glow
            let origin = UnitPoint(x: 0.18, y: 0.5)
            shape.fill(RQ.nav)
                .shadow(color: glow.opacity(dark ? 0.17 : 0.10), radius: 8)
                .overlay {
                    shape.fill(RadialGradient(colors: [glow.opacity(dark ? 0.22 : 0.13), glow.opacity(0.035)],
                                              center: origin, startRadius: 0, endRadius: 146))
                }
                .overlay {
                    shape.strokeBorder(LinearGradient(colors: [edge.opacity(0.66), edge.opacity(0.28)],
                                                      startPoint: .topLeading, endPoint: .bottomTrailing), lineWidth: 1)
                }
        } else {
            shape.fill(RQ.text.opacity(0.04))
                .overlay(shape.strokeBorder(RQ.text.opacity(0.06)))
        }
    }
}

private struct ActivityIcon: View {
    let phase: StreakStatus.Phase?
    @Environment(\.accessibilityReduceMotion) private var reduce
    @Environment(\.scenePhase) private var scene
    private var color: Color {
        switch phase {
        case nil: Color(rgb: 0xc4b5fd, light: 0x6844e1)
        case .inactive, .broken: RQ.subtle
        case .lastHour, .urgent: Color(rgb: 0xff8058)
        case .paused: Color(rgb: 0xe8a476)
        default: Color(rgb: 0xfb923c)
        }
    }

    var body: some View {
        let moving = !reduce && scene == .active && !ProcessInfo.processInfo.isLowPowerModeEnabled
        let cold = phase == .danger || phase == .urgent || phase == .lastHour
        TimelineView(.animation(minimumInterval: 1.0 / 20, paused: !moving)) { tick in
            let t = moving ? tick.date.timeIntervalSinceReferenceDate : 0
            ZStack {
                Circle().fill((phase == nil ? RQ.accent : color).opacity(0.19))
                    .shadow(color: (cold ? Color.blue : color).opacity(0.4), radius: 8)
                Icon(phase == nil ? "Headphones" : "Flame", 24, filled: phase != nil)
                    .foregroundStyle(color).opacity(phase == .paused ? 0.62 : 1)
                    .scaleEffect(1 + 0.06 * sin(t * (phase == .fulfilled ? 5 : 2)))
                    .rotationEffect(.degrees(cold ? sin(22 * t) * 6 : 0))
                if moving {
                    ForEach(0..<4) { i in
                        let u = (t / 2.4 + Double(i) / 4).truncatingRemainder(dividingBy: 1)
                        Group {
                            if phase == nil { Text(i == 1 ? "♫" : "♪").font(.caption2.bold()) }
                            else { Circle().frame(width: 3, height: 3) }
                        }.foregroundStyle(cold && i.isMultiple(of: 2) ? Color.cyan : color)
                            .opacity(sin(u * .pi))
                            .offset(x: (i.isMultiple(of: 2) ? 1 : -1) * (13 + sin(5 * u) * 4),
                                    y: (phase == .broken || phase == .urgent ? 1 : -1) * (4 + 25 * u))
                    }
                }
            }
        }.frame(width: 44, height: 44).accessibilityHidden(true)
    }
}

struct ActivityScreen: View {
    @ObservedObject var store: StreakStore
    var body: some View {
        let state = store.status(Date())
        ScrollView {
            VStack(alignment: .leading, spacing: 20) {
                Text("Tu actividad").font(.largeTitle.bold())
                HStack(spacing: 16) {
                    ActivityIcon(phase: state.phase)
                    VStack(alignment: .leading, spacing: 4) {
                        Text("\(state.days) \(state.days == 1 ? "día" : "días") · \(state.label)").font(.headline)
                        Text("Récord: \(store.snapshot.longest_streak) días").foregroundStyle(RQ.muted)
                    }
                }
                Text("\(store.minutes / 60) h \(store.minutes % 60) min en los últimos 30 días").font(.subheadline)
                if store.demo {
                    Text("Sesión local · La prueba no cambia la racha de tu cuenta.").font(.caption).foregroundStyle(RQ.muted)
                }
                if let offer = store.offer {
                    Text("Recuperaciones: \(offer.remaining) de \(offer.monthly_limit) disponibles este mes.").font(.subheadline)
                }
                SectionTitle(title: "Trofeos de racha", subtitle: "Toca un trofeo conseguido para volver a celebrarlo.")
                gallery(values: Array(Set(Celebration.days + store.awards)).sorted(), hours: false)
                SectionTitle(title: "Horas de música")
                gallery(values: Celebration.hours, hours: true)
            }.padding(16)
        }.musicBackground().navigationBarTitleDisplayMode(.inline).refreshable { store.refresh() }
    }
    private func gallery(values: [Int], hours: Bool) -> some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 88), spacing: 8)], spacing: 8) {
            ForEach(values, id: \.self) { value in
                let earned = (hours ? store.hours : store.awards).contains(value)
                let item = Celebration(kind: hours ? .hours : .replay, value: value)
                Button { store.replay(value, isHours: hours) } label: {
                    VStack(spacing: 10) {
                        Icon(item.symbol, 26, filled: !hours).foregroundStyle(earned ? item.tint : RQ.subtle)
                        Text("\(value) \(hours ? "h" : "días")").font(.caption.bold())
                            .foregroundStyle(earned ? RQ.text : RQ.subtle)
                    }.frame(maxWidth: .infinity, minHeight: 88)
                        .background(earned ? item.tint.opacity(0.12) : RQ.nav, in: .rect(cornerRadius: 12))
                }.buttonStyle(PressStyle()).disabled(!earned)
                    .accessibilityIdentifier("award.\(hours ? "hours" : "days").\(value)")
                    .accessibilityValue(earned ? "Conseguido" : "Pendiente")
            }
        }
    }
}
