import BeaconKit
import SwiftUI

/// The hub's signals by state, fetched on open and every 60 s while open (signals-hub usage.md).
struct Signals: View {
    let model: Model
    let hub: String
    @Environment(Nav.self) private var nav
    @Environment(\.scenePhase) private var phase
    @State private var busy: [String: Asked] = [:]
    @State private var failed: [String: String] = [:]
    @State private var unfolded = false

    var body: some View {
        VStack(spacing: 0) {
            Header(title: "signals", sub: "from \(hub)", back: "monitors", close: nav.back)
            ScrollView {
                VStack(alignment: .leading, spacing: 12) { content }
                    .font(T.font()).screenBody()
            }
        }
        .background(T.bg)
        .task(id: phase) {
            while phase == .active, !Task.isCancelled {
                await fetch()
                try? await Task.sleep(for: .seconds(60))
            }
        }
    }

    @ViewBuilder var content: some View {
        let note = model.signalsNote
        if case .unreachable(let why) = note, let at = model.signals?.at {
            HStack(spacing: 6) { Dot(color: T.amber); Text("signals from \(hhmm(at)) · \(why)") }
                .foregroundStyle(T.amber).padding(.horizontal, 4)
        }
        if case .notServed = note {
            WordCard(art: true, phrase: "dark lamp · \(hub) serves no signals")
        } else if let shown = model.signals {
            if shown.body.signals.isEmpty {
                WordCard(phrase: "calm sea · no signals")
            } else {
                Group {
                    ForEach([SignalState.new, .routed, .muted], id: \.self) { card($0, shown.body.signals($0)) }
                    fold(shown.body.signals(.resolved))
                }
                .opacity(note == nil ? 1 : 0.45)
            }
            if note == nil {
                Text("updated \(hhmm(shown.at)) · every 60s while open").font(T.font(11)).foregroundStyle(T.mute)
                    .padding(.horizontal, 4)
            }
        } else if case .unreachable(let why) = note {
            WordCard(phrase: "● signals unreachable · \(why)", color: T.amber)
        } else {
            WordCard(phrase: "↻ reading the signals")
        }
    }

    @ViewBuilder func card(_ state: SignalState, _ xs: [Signal]) -> some View {
        let label = [SignalState.new: "not yet sent on", .routed: "sent on", .muted: "not sent while muted"]
        if !xs.isEmpty {
            Card(rule: state == .new ? T.red : nil) {
                HStack {
                    Text("~ \(state.rawValue) \(Text("\(xs.count)").foregroundStyle(T.mute))").foregroundStyle(T.fg)
                    Spacer()
                    Text("\(label[state] ?? "")\(failingCount(xs))").font(T.font(11)).foregroundStyle(T.mute)
                }
                .padding(.horizontal, 12).padding(.vertical, 8)
                .overlay(alignment: .bottom) { T.line.frame(height: 1) }
                rows(xs)
            }
        }
    }

    func failingCount(_ xs: [Signal]) -> Text {
        let n = xs.count { $0.failing != nil }
        return n == 0 ? Text("") : Text(" · \(Text("\(n) failing").foregroundStyle(T.amber))")
    }

    @ViewBuilder func fold(_ xs: [Signal]) -> some View {
        if !xs.isEmpty {
            Card {
                HStack {
                    Text("~ resolved \(Text("\(xs.count)").foregroundStyle(T.mute))").foregroundStyle(T.fg)
                    Spacer()
                    Key(title: unfolded ? "hide" : "show") { unfolded.toggle() }
                }
                .padding(.leading, 12)
                if unfolded {
                    T.line.frame(height: 1)
                    rows(xs)
                }
            }
        }
    }

    func rows(_ xs: [Signal]) -> some View {
        ForEach(xs) { s in
            if s.id != xs.first?.id { T.line.frame(height: 1) }
            SignalRow(signal: s, busy: busy[s.id], failure: failed[s.id], moves: moves(s)) { ask($0, s) }
        }
    }

    /// Mute or resolve, unmute or resolve on a muted row; none while the hub is unreachable or a move is out.
    func moves(_ s: Signal) -> [Asked] {
        guard model.signalsNote == nil, busy[s.id] == nil else { return [] }
        switch s.state {
        case .new, .routed: return [.mute, .resolve]
        case .muted: return [.unmute, .resolve]
        case .resolved: return []
        }
    }

    func ask(_ move: Asked, _ s: Signal) {
        guard let host = model.config?.hub?.host else { return }
        (busy[s.id], failed[s.id]) = (move, nil)
        Task {
            if let why = await HostMetrics().ask(move, signal: s.id, on: host) {
                failed[s.id] = "✕ \(move.rawValue) failed · \(why)"
            } else {
                await fetch()
            }
            busy[s.id] = nil
        }
    }

    func fetch() async {
        await model.fetchSignals()
        if model.signalsNote == nil { failed = [:] }
    }
}
