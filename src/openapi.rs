use std::collections::BTreeMap;

use crate::json::escape_json;

pub fn generate_openapi(routes: &[(String, String)]) -> String {
    let mut paths: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for (method, path) in routes {
        paths
            .entry(path.clone())
            .or_default()
            .push(method.to_lowercase());
    }

    let mut path_entries = Vec::new();
    for (path, methods) in paths {
        let mut path_params = Vec::new();
        for seg in path.trim_matches('/').split('/') {
            if seg.starts_with('{') && seg.ends_with('}') && seg.len() > 2 {
                let pname = &seg[1..seg.len() - 1];
                path_params.push(format!(
                    "{{\"name\":{},\"in\":\"path\",\"required\":true,\"schema\":{{\"type\":\"string\"}}}}",
                    escape_json(pname)
                ));
            }
        }
        let params_field = if path_params.is_empty() {
            String::new()
        } else {
            format!(",\"parameters\":[{}]", path_params.join(","))
        };

        let mut op_entries = Vec::new();
        for m in methods {
            op_entries.push(format!(
                "{}:{{\"summary\":{}{},\"responses\":{{\"200\":{{\"description\":\"Success\"}}}}}}",
                escape_json(&m),
                escape_json(&format!("{} {}", m.to_uppercase(), path)),
                params_field
            ));
        }
        path_entries.push(format!("{}:{{{}}}", escape_json(&path), op_entries.join(",")));
    }

    format!(
        "{{\"openapi\":\"3.0.3\",\"info\":{{\"title\":\"Xiaolang API\",\"version\":\"1.0.0\"}},\"paths\":{{{}}}}}",
        path_entries.join(",")
    )
}

pub fn swagger_ui_html() -> &'static str {
    r##"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="UTF-8" />
  <title>Xiaolang API Docs</title>
  <link rel="stylesheet" href="https://unpkg.com/swagger-ui-dist@5/swagger-ui.css" />
</head>
<body>
  <div id="swagger-ui"></div>
  <script src="https://unpkg.com/swagger-ui-dist@5/swagger-ui-bundle.js"></script>
  <script>
    window.onload = () => {
      SwaggerUIBundle({ url: "/openapi.json", dom_id: "#swagger-ui" });
    };
  </script>
</body>
</html>
"##
}
