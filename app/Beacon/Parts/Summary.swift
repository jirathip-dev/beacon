import BeaconKit
import SwiftUI

struct Summary: View {
    let snapshot: StatusSnapshot
    var body: some View {
        let down = snapshot.down.count
        VStack(alignment: .leading, spacing: 4) {
            if snapshot.offline {
                HStack(spacing: 8) {
                    Dot(color: T.amber)
                    Text("no network").foregroundStyle(T.amber)
                    Text("· \(snapshot.rows.count) unknown").font(T.font(11)).foregroundStyle(T.mute)
                    checked
                }
            } else {
                HStack(alignment: .firstTextBaseline, spacing: 14) {
                    Text("\(down) down").foregroundStyle(down > 0 ? T.red : T.mute)
                    Text("\(snapshot.upCount) up").foregroundStyle(T.green)
                    checked
                }
                .font(T.font(13, .bold))
            }
            if let failure = snapshot.configFailure {
                HStack(spacing: 8) {
                    Dot(color: T.amber)
                    Text("config from \(T.stamp(snapshot.configAt))").foregroundStyle(T.amber)
                    Text("· \(failure)").font(T.font(11)).foregroundStyle(T.mute).lineLimit(1)
                }
            }
        }
        .font(T.font())
        .padding(.horizontal, 4)
    }

    var checked: some View { Text("checked \(T.stamp(snapshot.at))").font(T.font(11)).foregroundStyle(T.mute) }
}
