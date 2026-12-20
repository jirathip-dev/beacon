import SwiftUI

struct Field: View {
    let label: String
    @Binding var value: String
    var placeholder = ""
    var dim = false
    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(T.font(11)).foregroundStyle(T.mute)
            TextField("", text: $value, prompt: Text(placeholder).foregroundStyle(T.mute), axis: .vertical)
                .lineLimit(1...2)
                .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                .foregroundStyle(dim ? T.mute : T.fg)
                .disabled(dim)
                .frame(maxWidth: .infinity, minHeight: T.hit, alignment: .leading)
                .padding(.horizontal, 10).padding(.vertical, 6)
                .background(T.card)
                .overlay(RoundedRectangle(cornerRadius: T.radius).stroke(T.edge, lineWidth: 1))
                .clipShape(RoundedRectangle(cornerRadius: T.radius))
        }
    }
}
