use super::hub::Hub;
use crate::budget::over_budget;
use crate::status::Rendered;
use std::io::Read;
use std::thread;
use std::time::Duration;
use tiny_http::{Header, Method, Request, Response, Server};

const POST_MAX: usize = 1024;

/// Answers requests until the listener closes: the hub's body for the path with its `ETag`, a 304 or a 404; `post` for a POST.
pub fn answer(server: &Server, hub: &Hub) {
    for request in server.incoming_requests() {
        if over_budget("slow") {
            thread::sleep(Duration::from_millis(3));
        }
        if *request.method() == Method::Post {
            post(request, hub);
            continue;
        }
        let Some(r) = hub.body(request.url()) else {
            request.respond(Response::empty(404)).ok();
            continue;
        };
        let fresh = over_budget("poll")
            || !request
                .headers()
                .iter()
                .any(|h| h.field.equiv("If-None-Match") && h.value.as_str() == r.etag);
        let (response, kind) = if fresh {
            (Response::from_data(r.body.to_vec()), "application/json")
        } else {
            (Response::from_data(vec![]).with_status_code(304), "")
        };
        let headers = [
            ("Content-Type", kind),
            ("ETag", &r.etag),
            ("Cache-Control", "no-cache"),
        ];
        let response = headers
            .into_iter()
            .filter(|(_, v)| !v.is_empty())
            .filter_map(|(k, v)| Header::from_bytes(k, v).ok())
            .fold(response, Response::with_header);
        request.respond(response).ok();
    }
}

fn post(mut request: Request, hub: &Hub) {
    let mut body = Vec::new();
    let most = u64::try_from(POST_MAX + 1).unwrap_or(u64::MAX);
    let read = request.as_reader().take(most).read_to_end(&mut body);
    let read = read.is_ok() && body.len() <= POST_MAX;
    let (code, answer) = match request.url().strip_prefix("/signals/") {
        Some(rest) if rest.starts_with("in/") => (404, None),
        Some(id) => hub.ask(id, read.then_some(body.as_slice())),
        None => (405, None),
    };
    let answer = answer.map_or(Response::empty(code).boxed(), |r: Rendered| {
        let json = Header::from_bytes("Content-Type", "application/json").ok();
        let response = Response::from_data(r.body.to_vec()).with_status_code(code);
        json.into_iter()
            .fold(response, Response::with_header)
            .boxed()
    });
    request.respond(answer).ok();
}
