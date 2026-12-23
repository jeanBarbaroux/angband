//! Messages JSON du protocole LAN Govee.

use angband_core::config::Rgb;
use angband_core::govee::{Look, SeenLight};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Msg {
    Scan,
    Status,
    Turn(bool),
    Brightness(u8),
    Color(Rgb),
    Kelvin(u16),
}

impl Msg {
    pub fn encode(&self) -> String {
        let (cmd, data) = match *self {
            Msg::Scan => ("scan", json!({"account_topic": "reserve"})),
            Msg::Status => ("devStatus", json!({})),
            Msg::Turn(on) => ("turn", json!({"value": u8::from(on)})),
            Msg::Brightness(b) => ("brightness", json!({"value": b})),
            Msg::Color(Rgb(r, g, b)) => (
                "colorwc",
                json!({"color": {"r": r, "g": g, "b": b}, "colorTemInKelvin": 0}),
            ),
            Msg::Kelvin(k) => (
                "colorwc",
                json!({"color": {"r": 0, "g": 0, "b": 0}, "colorTemInKelvin": k}),
            ),
        };
        json!({"msg": {"cmd": cmd, "data": data}}).to_string()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Seen(SeenLight),
    Status(Look),
}

pub fn decode(bytes: &[u8]) -> Option<Reply> {
    let v: Value = serde_json::from_slice(bytes).ok()?;
    let msg = v.get("msg")?;
    let data = msg.get("data")?;
    let text = |k: &str| data.get(k).and_then(Value::as_str).map(str::to_owned);
    match msg.get("cmd")?.as_str()? {
        "scan" => {
            let ip = text("ip")?;
            ip.parse::<std::net::Ipv4Addr>().ok()?;
            Some(Reply::Seen(SeenLight {
                id: text("device").filter(|s| !s.is_empty())?,
                ip,
                sku: text("sku").unwrap_or_default(),
            }))
        }
        "devStatus" => {
            let num = |v: Option<&Value>| v.and_then(Value::as_u64);
            let channel = |k: &str| num(data.get("color")?.get(k)).and_then(|n| u8::try_from(n).ok());
            let kelvin = num(data.get("colorTemInKelvin"))
                .and_then(|k| u16::try_from(k).ok())
                .filter(|k| *k > 0);
            let color = match (channel("r"), channel("g"), channel("b")) {
                (Some(r), Some(g), Some(b)) if kelvin.is_none() => Some(Rgb(r, g, b)),
                _ => None,
            };
            Some(Reply::Status(Look {
                on: num(data.get("onOff")).map(|n| n != 0),
                brightness: num(data.get("brightness")).map(|n| n.min(100) as u8),
                color,
                kelvin,
            }))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_documented_messages() {
        let same = |m: Msg, text: &str| {
            let a: Value = serde_json::from_str(&m.encode()).unwrap();
            assert_eq!(a, serde_json::from_str::<Value>(text).unwrap());
        };
        same(Msg::Turn(true), r#"{"msg":{"cmd":"turn","data":{"value":1}}}"#);
        same(
            Msg::Brightness(50),
            r#"{"msg":{"cmd":"brightness","data":{"value":50}}}"#,
        );
        same(
            Msg::Color(Rgb(1, 2, 3)),
            r#"{"msg":{"cmd":"colorwc","data":{"color":{"r":1,"g":2,"b":3},"colorTemInKelvin":0}}}"#,
        );
        same(
            Msg::Scan,
            r#"{"msg":{"cmd":"scan","data":{"account_topic":"reserve"}}}"#,
        );
    }

    #[test]
    fn decodes_replies() {
        let scan =
            br#"{"msg":{"cmd":"scan","data":{"ip":"192.168.1.23","device":"1F:80:C5:32:32:36:72:4E","sku":"H618A"}}}"#;
        assert_eq!(
            decode(scan),
            Some(Reply::Seen(SeenLight {
                id: "1F:80:C5:32:32:36:72:4E".into(),
                ip: "192.168.1.23".into(),
                sku: "H618A".into()
            }))
        );
        let status = br#"{"msg":{"cmd":"devStatus","data":{"onOff":1,"brightness":70,"color":{"r":9,"g":8,"b":7},"colorTemInKelvin":0}}}"#;
        assert_eq!(
            decode(status),
            Some(Reply::Status(Look {
                on: Some(true),
                brightness: Some(70),
                color: Some(Rgb(9, 8, 7)),
                kelvin: None
            }))
        );
        assert_eq!(decode(b"pas du json"), None);
    }
}
