import BeaconKit
import Foundation
import Testing

let signalsURL = "https://host.example.ts.net/signals"
let signalsBody = #"""
{"version":1,"hub":"mini","later":true,"signals":[
 {"id":"3f9a1c0e88b2d071","source":"grafana","fingerprint":"f","title":"HighLatency api-gw","detail":"","count":1,
  "first_seen":"2026-12-14T00:00:00Z","last_seen":"2026-12-14T09:12:00Z","state":"new","since":"2026-12-14T09:12:00Z",
  "fired":null,"failing":null,"labels":{"team":"web"}},
 {"id":"91c3f8b0a2d46e75","source":"grafana","title":"CertExpiry","count":2,"last_seen":"2026-12-14T05:29:00Z","state":"snoozed"},
 {"id":"0c55e9aa41f7b3d2","source":"beacon","title":"boat-2/runner down","count":31,"last_seen":"2026-12-14T09:10:00Z",
  "state":"muted","fired":{"route":"cooee","at":"2026-12-13T03:00:00Z","reference":"cooee"}},
 {"id":"2b9f4e1a7c05d38e","source":"drover","title":"panic","count":2,"last_seen":"2026-12-13T16:31:00Z","state":"resolved"}
]}
"""#

func hub() throws -> Host {
    let c = try JSONDecoder().decode(MonitorsConfig.self, from: Data(#"""
        {"version":1,"monitors":[],"hosts":\#(hosts),"signals":{"hub":"mini","fleet":"beacon","sources":{"beacon":{"kind":"checks"}}}}
        """#.utf8))
    let hub = try #require(c.hub)
    #expect(hub.name == "mini")
    return hub.host
}

@Test func hubIsTheSignalsHostAndAbsentWithoutIt() throws {
    #expect(try hub().signalsURL.absoluteString == signalsURL)
    #expect(try config("", hosts: hosts).hub == nil)
    let elsewhere = #"{"version":1,"monitors":[],"hosts":\#(hosts),"signals":{"hub":"gone","sources":{}}}"#
    #expect(try JSONDecoder().decode(MonitorsConfig.self, from: Data(elsewhere.utf8)).hub == nil)
}

@Test func signalsDecodeTolerantly() throws {
    let b = try SignalsBody.decode(Data(signalsBody.utf8))
    #expect(b.hub == "mini" && b.signals.count == 4)
    #expect(b.signals(.new).map(\.id) == ["3f9a1c0e88b2d071", "91c3f8b0a2d46e75"])
    #expect(b.signals(.muted).map(\.count) == [31] && b.signals(.resolved).map(\.source) == ["drover"])
    #expect(b.signals(.routed).isEmpty)
    #expect(b.signals[0].last_seen == Date(timeIntervalSince1970: 1_797_239_520))
    let v2 = signalsBody.replacingOccurrences(of: #""version":1"#, with: #""version":2"#)
    #expect(throws: (any Error).self) { try SignalsBody.decode(Data(v2.utf8)) }
}

@Test func signalsFetchWithETag() async throws {
    let host = try hub()
    let t = MockTransport(replies: [signalsURL: .success((200, signalsBody, ["ETag": "\"s1\""]))])
    let reply = await HostMetrics(t).fetch(host.signalsURL, etag: nil, timeout: 4, decode: SignalsBody.decode)
    guard case .fresh(let b, "\"s1\"") = reply else { Issue.record("\(reply)"); return }
    #expect(b.signals.count == 4)
    t.replies[signalsURL] = .success((304, "", [:]))
    guard case .unchanged = await HostMetrics(t).fetch(host.signalsURL, etag: "\"s1\"", timeout: 4, decode: SignalsBody.decode)
    else { Issue.record("304"); return }
    #expect(t.requests.map { $0.0.value(forHTTPHeaderField: "If-None-Match") } == [nil, "\"s1\""])
}

@Test(arguments: [(Asked.mute, "muted"), (.unmute, "routed"), (.resolve, "resolved")])
func askPostsTheState(move: Asked, state: String) async throws {
    let url = signalsURL + "/0c55e9aa41f7b3d2"
    let t = MockTransport(replies: [url: .success((200, "{}", [:]))])
    #expect(await HostMetrics(t).ask(move, signal: "0c55e9aa41f7b3d2", on: try hub()) == nil)
    let (request, timeout) = try #require(t.requests.first)
    #expect(request.httpMethod == "POST" && request.url?.absoluteString == url && timeout == 4)
    #expect(request.httpBody.map { String(decoding: $0, as: UTF8.self) } == #"{"state":"\#(state)"}"#)
}

@Test func askSaysWhyItFailed() async throws {
    let url = signalsURL + "/x"
    let failure = { (reply: Result<MockTransport.Reply, URLError>) in
        await HostMetrics(MockTransport(replies: [url: reply])).ask(.resolve, signal: "x", on: try hub())
    }
    #expect(try await failure(.success((409, #"{"error":"already resolved"}"#, [:]))) == "already resolved")
    #expect(try await failure(.success((404, "", [:]))) == "no such signal")
    #expect(try await failure(.success((500, "", [:]))) == "HTTP 500")
    #expect(try await failure(.failure(URLError(.timedOut))) == "timeout after 4s")
}

func failingSignal(_ failing: String) throws -> Signal {
    let body = #"""
        {"version":1,"hub":"mini","signals":[{"id":"7d10","source":"cooee","title":"deploy of web failed","count":2,
         "last_seen":"2026-12-14T09:20:00Z","state":"new"\#(failing)}]}
        """#
    return try #require(SignalsBody.decode(Data(body.utf8)).signals.first)
}

@Test func failingDecodesWholeOrNotAtAll() throws {
    let web = try failingSignal(#","failing":{"tries":2,"next_at":"2026-12-14T09:35:00Z","error":"cooee: 502"}"#)
    let f = try #require(web.failing)
    #expect(f.tries == 2 && f.error == "cooee: 502" && !f.usedUp)
    #expect(f.next_at == Date(timeIntervalSince1970: 1_797_240_900))
    #expect(try failingSignal(#","failing":{"tries":3,"next_at":"2026-12-14T09:35:00Z","error":"e"}"#).failing?.usedUp == false)
    #expect(try failingSignal(#","failing":{"tries":4,"next_at":"2026-12-14T09:00:00Z","error":"e"}"#).failing?.usedUp == true)
}

@Test(arguments: [
    "", #","failing":null"#, #","failing":"x""#, #","failing":{}"#,
    #","failing":{"tries":"2","next_at":"2026-12-14T09:35:00Z","error":"e"}"#,
    #","failing":{"tries":2.5,"next_at":"2026-12-14T09:35:00Z","error":"e"}"#,
    #","failing":{"tries":0,"next_at":"2026-12-14T09:35:00Z","error":"e"}"#,
    #","failing":{"tries":1,"error":"e"}"#,
    #","failing":{"tries":1,"next_at":"soon","error":"e"}"#,
    #","failing":{"tries":1,"next_at":"2026-12-14T09:35:00Z","error":5}"#,
])
func malformedFailingIsNull(failing: String) throws {
    let s = try failingSignal(failing)
    #expect(s.failing == nil && s.title == "deploy of web failed" && s.state == .new)
}
