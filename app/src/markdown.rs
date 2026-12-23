//! Lo que escriben las IA, de Markdown a HTML que se puede enseñar sin riesgo.

use pulldown_cmark::{CowStr, Event, Options, Parser, Tag, TagEnd, html};

/// El HTML que venga en el texto se enseña como texto, las imágenes se quedan en su
/// descripción y solo se enlaza a la web: nada se carga ni se ejecuta desde un mensaje.
pub fn to_html(text: &str) -> String {
    let options = Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS;
    let mut dropped_links = vec![];
    let events = Parser::new_ext(text, options).filter_map(|event| match event {
        Event::Html(text) | Event::InlineHtml(text) => Some(Event::Text(text)),
        Event::Start(Tag::Image { .. }) | Event::End(TagEnd::Image) => None,
        Event::Start(Tag::Link { ref dest_url, .. }) => {
            let keep = is_web(dest_url);
            dropped_links.push(!keep);
            keep.then_some(event)
        }
        Event::End(TagEnd::Link) => (dropped_links.pop() == Some(false)).then_some(event),
        // Un salto de línea suelto lo ponen porque quieren un salto de línea.
        Event::SoftBreak => Some(Event::HardBreak),
        _ => Some(event),
    });
    let mut out = String::new();
    html::push_html(&mut out, events);
    out
}

pub fn is_web(url: &CowStr) -> bool {
    ["https://", "http://", "mailto:"].iter().any(|scheme| url.starts_with(scheme))
}

#[cfg(test)]
mod tests {
    use super::to_html;

    #[test]
    fn da_formato() {
        assert_eq!(to_html("Hola **tú**"), "<p>Hola <strong>tú</strong></p>\n");
        assert_eq!(to_html("[docs](https://a.b)"), "<p><a href=\"https://a.b\">docs</a></p>\n");
    }

    #[test]
    fn no_deja_pasar_nada_que_se_ejecute_o_se_cargue() {
        let out = to_html(
            "<script>x()</script>\n\n<img src=x onerror=x()> [a](javascript:x()) ![foto](https://a.b/c.png) \
             [src/a.js](/home/yo/src/a.js)",
        );
        assert!(!out.contains("<script") && !out.contains("<img") && !out.contains("<a "), "{out}");
        assert!(out.contains("&lt;script&gt;") && out.contains("foto") && out.contains("src/a.js"));
    }
}
