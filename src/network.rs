use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::thread;
use std::time::Instant;

use serde_json::Value;

use crate::model::{AppEvent, MetricValue, NetCommand, POLL_INTERVAL};

pub struct PromClient {
    base: String,
}

impl PromClient {
    pub fn new(base: &str) -> Result<Self, String> {
        let base = base.trim().trim_end_matches('/').to_string();
        if base.is_empty() {
            return Err("Prometheus URL 为空".to_string());
        }
        Ok(Self { base })
    }

    pub fn fetch_names(&self) -> Result<Vec<String>, String> {
        let url = format!("{}/api/v1/label/__name__/values", self.base);
        let (status, body) = http_get(&url)?;
        if status != 200 {
            return Err(http_error(status, &body));
        }
        let value: Value = serde_json::from_slice(&body)
            .map_err(|err| format!("指标列表响应不是有效 JSON：{err}"))?;
        if value.get("status").and_then(Value::as_str) != Some("success") {
            let message = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("未知错误");
            return Err(format!("Prometheus 返回错误：{message}"));
        }
        let names = value
            .get("data")
            .and_then(Value::as_array)
            .ok_or_else(|| "指标列表响应缺少 data 数组".to_string())?
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
        Ok(names)
    }

    pub fn fetch_value(&self, metric: &str) -> MetricValue {
        match self.fetch_value_inner(metric) {
            Ok(Some(value)) => value,
            Ok(None) => MetricValue::NoData,
            Err(err) => MetricValue::Error(err),
        }
    }

    fn fetch_value_inner(&self, metric: &str) -> Result<Option<MetricValue>, String> {
        let encoded: String = url::form_urlencoded::byte_serialize(metric.as_bytes()).collect();
        let url = format!("{}/api/v1/query?query={encoded}", self.base);
        let (status, body) = http_get(&url)?;
        if status != 200 {
            return Err(http_error(status, &body));
        }
        let value: Value =
            serde_json::from_slice(&body).map_err(|err| format!("查询响应不是有效 JSON：{err}"))?;
        if value.get("status").and_then(Value::as_str) != Some("success") {
            let message = value
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("未知错误");
            return Err(format!("Prometheus 返回错误：{message}"));
        }

        let result_type = value
            .pointer("/data/resultType")
            .and_then(Value::as_str)
            .unwrap_or("");
        let result = value
            .pointer("/data/result")
            .ok_or_else(|| "查询响应缺少 data.result".to_string())?;

        match result_type {
            "vector" => {
                let Some(series) = result.as_array() else {
                    return Err("vector 结果不是数组".to_string());
                };
                if series.is_empty() {
                    return Ok(None);
                }
                let mut sum = 0.0_f64;
                let mut count = 0usize;
                for item in series {
                    if let Some(raw) = item.pointer("/value/1") {
                        sum += parse_prom_number(raw)?;
                        count += 1;
                    }
                }
                if count == 0 {
                    Ok(None)
                } else {
                    Ok(Some(MetricValue::Value {
                        value: sum,
                        series_count: count,
                    }))
                }
            }
            "scalar" => {
                let Some(raw) = result.get(1) else {
                    return Ok(None);
                };
                Ok(Some(MetricValue::Value {
                    value: parse_prom_number(raw)?,
                    series_count: 1,
                }))
            }
            other => Err(format!("不支持的 Prometheus 结果类型：{other}")),
        }
    }
}

fn parse_prom_number(value: &Value) -> Result<f64, String> {
    if let Some(text) = value.as_str() {
        return match text {
            "NaN" => Ok(f64::NAN),
            "+Inf" | "Inf" => Ok(f64::INFINITY),
            "-Inf" => Ok(f64::NEG_INFINITY),
            _ => text
                .parse::<f64>()
                .map_err(|_| format!("无法解析指标值：{text}")),
        };
    }
    value.as_f64().ok_or_else(|| "指标值不是数字".to_string())
}

fn http_error(status: u16, body: &[u8]) -> String {
    let detail = serde_json::from_slice::<Value>(body)
        .ok()
        .and_then(|value| {
            value
                .get("error")
                .and_then(Value::as_str)
                .map(str::to_string)
        });
    match detail {
        Some(detail) => format!("HTTP {status}: {detail}"),
        None => format!("HTTP {status}"),
    }
}

pub fn spawn_network_worker(
    cmd_rx: Receiver<NetCommand>,
    event_tx: async_channel::Sender<AppEvent>,
) {
    let result = thread::Builder::new()
        .name("prometheus-net".to_string())
        .spawn(move || worker_loop(cmd_rx, event_tx));
    if let Err(err) = result {
        eprintln!("failed to spawn Prometheus worker thread: {err}");
    }
}

fn worker_loop(cmd_rx: Receiver<NetCommand>, event_tx: async_channel::Sender<AppEvent>) {
    let mut url = String::new();
    let mut fields: Vec<String> = Vec::new();
    let mut names_loaded_for: Option<String> = None;
    let mut last_poll: Option<Instant> = None;
    let mut shut_down = false;

    while !shut_down {
        let mut polled_this_round = false;
        if !url.is_empty() && !fields.is_empty() {
            let due = last_poll
                .map(|at| at.elapsed() >= POLL_INTERVAL)
                .unwrap_or(true);
            if due {
                fetch_values_and_send(&url, &fields, &event_tx);
                last_poll = Some(Instant::now());
                polled_this_round = true;
            }
        }

        let wait = if polled_this_round {
            Some(std::time::Duration::ZERO)
        } else if url.is_empty() || fields.is_empty() {
            None
        } else {
            let elapsed = last_poll.map(|at| at.elapsed()).unwrap_or(POLL_INTERVAL);
            Some(POLL_INTERVAL.saturating_sub(elapsed))
        };

        let received = match wait {
            Some(duration) if duration.is_zero() => match cmd_rx.try_recv() {
                Ok(command) => Ok(command),
                Err(TryRecvError::Empty) => Err(RecvTimeoutError::Timeout),
                Err(TryRecvError::Disconnected) => Err(RecvTimeoutError::Disconnected),
            },
            Some(duration) => cmd_rx.recv_timeout(duration).map_err(|err| match err {
                RecvTimeoutError::Timeout => RecvTimeoutError::Timeout,
                RecvTimeoutError::Disconnected => RecvTimeoutError::Disconnected,
            }),
            None => cmd_rx.recv().map_err(|_| RecvTimeoutError::Disconnected),
        };

        match received {
            Ok(NetCommand::SetConfig {
                url: new_url,
                fields: new_fields,
                reload_names,
            }) => {
                let url_changed = new_url != url;
                url = new_url;
                fields = new_fields;
                if url_changed {
                    names_loaded_for = None;
                    last_poll = None;
                }
                if !url.is_empty() {
                    if reload_names || names_loaded_for.as_deref() != Some(url.as_str()) {
                        fetch_names_and_send(&url, &event_tx, &mut names_loaded_for);
                    }
                    if !fields.is_empty() {
                        fetch_values_and_send(&url, &fields, &event_tx);
                        last_poll = Some(Instant::now());
                    }
                }
            }
            Ok(NetCommand::RefreshNow) => {
                if !url.is_empty() {
                    fetch_names_and_send(&url, &event_tx, &mut names_loaded_for);
                    if !fields.is_empty() {
                        fetch_values_and_send(&url, &fields, &event_tx);
                        last_poll = Some(Instant::now());
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => shut_down = true,
        }
    }
}

fn fetch_names_and_send(
    url: &str,
    event_tx: &async_channel::Sender<AppEvent>,
    names_loaded_for: &mut Option<String>,
) {
    let result = PromClient::new(url).and_then(|client| client.fetch_names());
    if result.is_ok() {
        *names_loaded_for = Some(url.to_string());
    }
    let _ = event_tx.send_blocking(AppEvent::Names {
        url: url.to_string(),
        result,
    });
}

fn fetch_values_and_send(url: &str, fields: &[String], event_tx: &async_channel::Sender<AppEvent>) {
    let client = PromClient::new(url);
    let results: Vec<(String, MetricValue)> = fields
        .iter()
        .map(|field| {
            let value = match &client {
                Ok(client) => client.fetch_value(field),
                Err(err) => MetricValue::Error(err.clone()),
            };
            (field.clone(), value)
        })
        .collect();
    let _ = event_tx.send_blocking(AppEvent::Values {
        url: url.to_string(),
        results,
    });
}

// ---------------------------------------------------------------------------
// HTTP transport: WinHTTP on Windows, rustls-backed ureq elsewhere
// ---------------------------------------------------------------------------

#[cfg(windows)]
fn http_get(url: &str) -> Result<(u16, Vec<u8>), String> {
    use std::ffi::c_void;
    use std::ptr;

    use windows_sys::Win32::Foundation::GetLastError;
    use windows_sys::Win32::Networking::WinHttp::{
        ERROR_WINHTTP_CANNOT_CONNECT, ERROR_WINHTTP_CONNECTION_ERROR,
        ERROR_WINHTTP_NAME_NOT_RESOLVED, ERROR_WINHTTP_SECURE_FAILURE, ERROR_WINHTTP_TIMEOUT,
        WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_FLAG_SECURE, WINHTTP_QUERY_FLAG_NUMBER,
        WINHTTP_QUERY_STATUS_CODE, WinHttpCloseHandle, WinHttpConnect, WinHttpOpen,
        WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders, WinHttpReadData,
        WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetTimeouts,
    };

    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                unsafe {
                    WinHttpCloseHandle(self.0);
                }
            }
        }
    }

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn last_error(stage: &str) -> String {
        let code = unsafe { GetLastError() };
        let hint = match code {
            ERROR_WINHTTP_CANNOT_CONNECT => "无法连接到服务器",
            ERROR_WINHTTP_TIMEOUT => "请求超时",
            ERROR_WINHTTP_NAME_NOT_RESOLVED => "无法解析主机名",
            ERROR_WINHTTP_CONNECTION_ERROR => "连接被中断",
            ERROR_WINHTTP_SECURE_FAILURE => "TLS/证书校验失败",
            _ => "网络请求失败",
        };
        format!("{hint}（{stage}，WinHTTP 错误 {code}）")
    }

    let parsed = url::Url::parse(url).map_err(|_| "内部错误：无效的请求 URL".to_string())?;
    let host = parsed
        .host_str()
        .ok_or_else(|| "请求 URL 缺少主机名".to_string())?;
    let https = parsed.scheme() == "https";
    if !https && parsed.scheme() != "http" {
        return Err("仅支持 http/https".to_string());
    }
    let port = parsed
        .port_or_known_default()
        .unwrap_or(if https { 443 } else { 80 });
    let mut path = parsed.path().to_string();
    if path.is_empty() {
        path.push('/');
    }
    if let Some(query) = parsed.query() {
        path.push('?');
        path.push_str(query);
    }

    let agent = wide("PrometheusMenubar/0.1");
    let session = unsafe {
        WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        )
    };
    if session.is_null() {
        return Err(last_error("打开会话"));
    }
    let session = Handle(session);
    unsafe {
        WinHttpSetTimeouts(session.0, 5_000, 5_000, 10_000, 15_000);
    }

    let host_wide = wide(host);
    let connection = unsafe { WinHttpConnect(session.0, host_wide.as_ptr(), port, 0) };
    if connection.is_null() {
        return Err(last_error("建立连接"));
    }
    let connection = Handle(connection);

    let verb = wide("GET");
    let path_wide = wide(&path);
    let flags = if https { WINHTTP_FLAG_SECURE } else { 0 };
    let request = unsafe {
        WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path_wide.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null(),
            flags,
        )
    };
    if request.is_null() {
        return Err(last_error("创建请求"));
    }
    let request = Handle(request);

    let ok = unsafe { WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) };
    if ok == 0 {
        return Err(last_error("发送请求"));
    }
    let ok = unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) };
    if ok == 0 {
        return Err(last_error("等待响应"));
    }

    let mut status_code: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    let ok = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status_code as *mut u32).cast::<c_void>(),
            &mut status_len,
            ptr::null_mut(),
        )
    };
    if ok == 0 {
        return Err(last_error("读取状态码"));
    }

    let mut body: Vec<u8> = Vec::new();
    let mut buffer = [0u8; 16 * 1024];
    loop {
        let mut available: u32 = 0;
        let ok = unsafe { WinHttpQueryDataAvailable(request.0, &mut available) };
        if ok == 0 {
            return Err(last_error("查询响应长度"));
        }
        if available == 0 {
            break;
        }
        let to_read = available.min(buffer.len() as u32);
        let mut read: u32 = 0;
        let ok = unsafe {
            WinHttpReadData(
                request.0,
                buffer.as_mut_ptr().cast::<c_void>(),
                to_read,
                &mut read,
            )
        };
        if ok == 0 {
            return Err(last_error("读取响应"));
        }
        if read == 0 {
            break;
        }
        body.extend_from_slice(&buffer[..read as usize]);
        if body.len() > 32 * 1024 * 1024 {
            return Err("响应内容超过 32 MB 上限".to_string());
        }
    }

    Ok((status_code as u16, body))
}

#[cfg(not(windows))]
fn http_get(url: &str) -> Result<(u16, Vec<u8>), String> {
    use std::io::Read;
    use std::time::Duration;

    const MAX_BODY_BYTES: u64 = 32 * 1024 * 1024;

    let response = match ureq::get(url).timeout(Duration::from_secs(15)).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(_, response)) => response,
        Err(err) => return Err(format!("网络请求失败：{err}")),
    };
    let status = response.status();
    let mut body = Vec::new();
    response
        .into_reader()
        .take(MAX_BODY_BYTES + 1)
        .read_to_end(&mut body)
        .map_err(|err| format!("读取响应失败：{err}"))?;
    if body.len() as u64 > MAX_BODY_BYTES {
        return Err("响应内容超过 32 MB 上限".to_string());
    }
    Ok((status, body))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_vector_values_and_sums_multiple_series() {
        let body = br#"{"status":"success","data":{"resultType":"vector","result":[{"metric":{},"value":[1,"2.5"]},{"metric":{},"value":[1,"3"]}]}}"#;
        let value: Value = serde_json::from_slice(body).unwrap();
        let series = value.pointer("/data/result").unwrap().as_array().unwrap();
        let sum: f64 = series
            .iter()
            .map(|item| parse_prom_number(item.pointer("/value/1").unwrap()).unwrap())
            .sum();
        assert_eq!(sum, 5.5);
        assert_eq!(
            parse_prom_number(&Value::String("+Inf".into())).unwrap(),
            f64::INFINITY
        );
        assert!(
            parse_prom_number(&Value::String("NaN".into()))
                .unwrap()
                .is_nan()
        );
    }

    #[test]
    fn formats_http_errors_with_prometheus_detail() {
        assert_eq!(
            http_error(400, br#"{"status":"error","error":"invalid query"}"#),
            "HTTP 400: invalid query"
        );
        assert_eq!(http_error(502, b"bad gateway"), "HTTP 502");
    }
}
