import SwiftUI

/// A lowercase `[key]` in the accent colour, with a 44 pt hit area whatever its text width.
struct Key: View {
    let title: String
    var enabled = true
    /// A count after the title, in red bold; none when nil or 0.
    var count: Int?
    let action: () -> Void
    var body: some View {
        Button {
            if enabled { action() }
        } label: {
            Text("[\(title)\(tally)]")
                .font(T.font())
                .foregroundStyle(enabled ? T.accent : T.mute)
                .frame(minWidth: T.hit, minHeight: T.hit)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .allowsHitTesting(enabled)
    }

    var tally: Text {
        guard let count, count > 0 else { return Text("") }
        return Text(" \(Text("\(count)").bold().foregroundStyle(T.red))")
    }
}
