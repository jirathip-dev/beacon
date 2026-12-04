import SwiftUI

/// A rounded card with Cooee's 1 pt edge and an optional coloured top rule.
struct Card<Content: View>: View {
    var rule: Color? = nil
    @ViewBuilder let content: Content
    var body: some View {
        VStack(alignment: .leading, spacing: 0) { content }
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(T.card)
            .overlay(alignment: .top) { if let rule { rule.frame(height: 3) } }
            .clipShape(RoundedRectangle(cornerRadius: T.radius))
            .overlay(RoundedRectangle(cornerRadius: T.radius).stroke(T.edge, lineWidth: 1))
    }
}
