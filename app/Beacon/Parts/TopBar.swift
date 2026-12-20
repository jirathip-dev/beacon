import SwiftUI

struct TopBar: View {
    let title: String
    var key: String? = nil
    var action: () -> Void = {}
    /// A key before `key`.
    var extra: Key?
    var body: some View {
        HStack(spacing: 0) {
            Text(title).font(T.font(15, .bold)).foregroundStyle(T.fg)
            Spacer()
            if let extra { extra }
            if let key { Key(title: key, action: action) }
        }
        .frame(minHeight: T.hit)
        .padding(.leading, 16).padding(.trailing, 10)
        .overlay(alignment: .bottom) { T.line.frame(height: 1) }
    }
}
