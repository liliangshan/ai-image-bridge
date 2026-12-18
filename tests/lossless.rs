use ai_image_bridge::images::{Error, Plan};
use std::collections::BTreeMap;

const LINK: &str = "https://cdn.invalid/photo?x=1&y=2";

#[test]
fn only_image_tokens_change() {
    let uri = r#""data:image\/gif;base64,R0lGODlh""#;
    let source = r#"{ "data":"R0lGODlh", "type":"base64", "media_type":"image/gif" }"#;
    let metadata = r#""extra":[18446744073709551617,0.123456789012345678901,-0,1.00e+999,"中\/\n"], "unknown":1,"unknown":2,"text":"data:image\/gif;base64,R0lGODlh""#;
    for (route, fields, token, replacement) in [
        (
            "/v1/chat/completions",
            r#""messages":[{"content":[{"type":"image_url","image_url":{"detail":"high","url": @}},{"type":"text","text":"data:image/gif;base64,R0lGODlh"}]}]"#,
            uri,
            format!("\"{LINK}\""),
        ),
        (
            "/v1/responses",
            r#""input":[{"type":"function_call_output","call_id":"tool_7","output":[{"type":"input_image","image_url":@},{"type":"input_image","file_id":"keep"}]},{"content":[{"type":"input_image","image_url":@}]}]"#,
            uri,
            format!("\"{LINK}\""),
        ),
        (
            "/v1/messages",
            r#""messages":[{"content":[{"type":"tool_result","tool_use_id":"a/b","content":[{"type":"image","source": @,"other":1.000}]},{"type":"image","source":@}]}]"#,
            source,
            format!(r#"{{"type":"url","url":"{LINK}"}}"#),
        ),
    ] {
        let template = format!(" \n{{ {metadata},\r\n {fields} }}\t");
        let input = template.replace('@', token);
        let expected = template.replace('@', &replacement);
        let plan = Plan::scan(route, input.as_bytes(), 6).unwrap();
        assert_eq!(plan.images().len(), 1);
        let links = BTreeMap::from([(*plan.images().keys().next().unwrap(), LINK.to_owned())]);
        assert_eq!(plan.replace(&links).unwrap(), expected.as_bytes());
        let noop = Plan::scan(route, expected.as_bytes(), 6).unwrap();
        assert!(noop.images().is_empty());
        assert_eq!(noop.replace(&BTreeMap::new()).unwrap(), expected.as_bytes());
        assert!(matches!(
            Plan::scan(route, input.as_bytes(), 5),
            Err(Error::TooLarge)
        ));
        let bad = input.replace("R0lGODlh", "QUJDREVG");
        assert!(matches!(
            Plan::scan(route, bad.as_bytes(), 6),
            Err(Error::Invalid)
        ));
    }
}
