import SwiftUI

/// A centred card for a list with nothing to show yet, in Cooee's "phrase · plain words" form.
struct StateCard: View {
    var glyph: String? = nil
    let phrase: String
    let plain: String
    var key: (String, () -> Void)? = nil
    var body: some View {
        Card {
            VStack(spacing: 10) {
                if let glyph { Text(glyph).font(T.font(28)).foregroundStyle(T.mute) }
                HStack(spacing: 0) {
                    Text(phrase).foregroundStyle(T.fg)
                    Text(" · \(plain)").font(T.font(11)).foregroundStyle(T.mute)
                }
                if let key { Key(title: key.0, action: key.1) }
            }
            .font(T.font())
            .frame(maxWidth: .infinity)
            .padding(.vertical, key == nil ? 28 : 18)
        }
    }
}
