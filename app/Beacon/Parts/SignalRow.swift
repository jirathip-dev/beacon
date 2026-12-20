import BeaconKit
import SwiftUI

/// One signal: its dot and title (two lines at most), then `source · N× · last seen`; swipe left for its moves.
struct SignalRow: View {
    let signal: Signal
    /// The move whose POST is out; the row reads `↻ muting…` meanwhile.
    var busy: Asked?
    /// The inline line under the row after a failed move.
    var failure: String?
    /// What a left swipe offers; none turns swiping off.
    var moves: [Asked] = []
    var act: (Asked) -> Void = { _ in }
    @State private var open = false
    @State private var shift: CGFloat = 0

    private static let width: CGFloat = 88
    private var reach: CGFloat { Self.width * CGFloat(moves.count) }

    var body: some View {
        face
            .offset(x: shift)
            .background(alignment: .trailing) {
                if shift < 0 {
                    HStack(spacing: 0) {
                        ForEach(moves, id: \.self) { move in
                            Button {
                                close()
                                act(move)
                            } label: {
                                Text(move.rawValue).font(T.font(13, .bold)).foregroundStyle(T.bg)
                                    .frame(width: Self.width).frame(maxHeight: .infinity)
                                    .background(color(move))
                            }
                            .buttonStyle(.plain)
                        }
                    }
                }
            }
            .clipped()
            .simultaneousGesture(swipe, isEnabled: !moves.isEmpty)
            .onChange(of: moves) { if moves.isEmpty { close() } }
    }

    var face: some View {
        VStack(alignment: .leading, spacing: 2) {
            HStack(alignment: .top, spacing: 8) {
                Dot(color: dot).padding(.top, 5)
                Text(signal.title).lineLimit(2)
                    .foregroundStyle([.muted, .resolved].contains(signal.state) ? T.mute : T.fg)
            }
            Group {
                Text("\(signal.source) · \(signal.count)× · \(tail)").foregroundStyle(T.mute)
                if let failing = signal.failing {
                    Text("! route failing · \(failing.tries) \(failing.tries == 1 ? "try" : "tries") · \(retry(failing))")
                        .foregroundStyle(T.amber)
                    Text(failing.error).foregroundStyle(T.mute).lineLimit(2)
                }
                if let failure { Text(failure).foregroundStyle(T.red) }
            }
            .font(T.font(11)).padding(.leading, 15)
        }
        .font(T.font())
        .padding(.horizontal, 12).padding(.vertical, 8)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(T.card)
        .overlay(alignment: .leading) { if signal.state == .new { T.red.frame(width: 3) } }
    }

    var tail: Text {
        if let busy { return Text("↻ \(busy.rawValue.dropLast())ing…").foregroundStyle(T.accent) }
        return Text("last seen \(stamp(Int(signal.last_seen.timeIntervalSince1970)))")
    }

    func retry(_ failing: Failing) -> String {
        failing.usedUp ? "retries used up" : "next try \(stamp(Int(failing.next_at.timeIntervalSince1970)))"
    }

    var dot: Color {
        switch signal.state {
        case .new: T.red
        case .routed: T.amber
        case .muted: T.mute
        case .resolved: T.green
        }
    }

    func color(_ move: Asked) -> Color {
        switch move {
        case .mute: T.mute
        case .unmute: T.accent
        case .resolve: T.green
        }
    }

    var swipe: some Gesture {
        DragGesture(minimumDistance: 16)
            .onChanged { v in
                guard abs(v.translation.width) > abs(v.translation.height) else { return }
                shift = min(0, max(-reach, (open ? -reach : 0) + v.translation.width))
            }
            .onEnded { _ in
                open = shift < -reach / 2
                withAnimation(.snappy) { shift = open ? -reach : 0 }
            }
    }

    func close() {
        open = false
        withAnimation(.snappy) { shift = 0 }
    }
}
