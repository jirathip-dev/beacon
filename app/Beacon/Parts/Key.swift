import SwiftUI

/// A lowercase `[key]` in the accent colour, with a 44 pt hit area whatever its text width.
struct Key: View {
    let title: String
    var enabled = true
    let action: () -> Void
    var body: some View {
        Button {
            if enabled { action() }
        } label: {
            Text("[\(title)]")
                .font(T.font())
                .foregroundStyle(enabled ? T.accent : T.mute)
                .frame(minWidth: T.hit, minHeight: T.hit)
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .allowsHitTesting(enabled)
    }
}
