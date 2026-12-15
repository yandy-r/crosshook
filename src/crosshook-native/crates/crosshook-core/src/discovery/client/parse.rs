use super::{DiscoveryError, RssItem};

pub(super) fn parse_rss_items(xml: &str) -> Result<Vec<RssItem>, DiscoveryError> {
    use quick_xml::events::Event;
    use quick_xml::reader::Reader;

    let mut reader = Reader::from_str(xml);
    let mut items = Vec::new();
    let mut in_item = false;
    let mut current_tag = String::new();
    let mut title = String::new();
    let mut link = String::new();
    let mut pub_date = String::new();

    loop {
        match reader.read_event() {
            Ok(Event::Start(ref e)) => {
                let tag_name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if tag_name == "item" {
                    in_item = true;
                    title.clear();
                    link.clear();
                    pub_date.clear();
                } else if in_item {
                    current_tag = tag_name;
                }
            }
            Ok(Event::Text(ref e)) if in_item => {
                let text = e.decode().unwrap_or_default();
                if let Some(field) = item_field(&current_tag, &mut title, &mut link, &mut pub_date)
                {
                    field.push_str(&text);
                }
            }
            Ok(Event::CData(ref e)) if in_item => {
                let text = e.decode().unwrap_or_default();
                if let Some(field) = item_field(&current_tag, &mut title, &mut link, &mut pub_date)
                {
                    field.push_str(&text);
                }
            }
            Ok(Event::GeneralRef(ref e)) if in_item => {
                if let Some(field) = item_field(&current_tag, &mut title, &mut link, &mut pub_date)
                {
                    push_reference(field, e);
                }
            }
            Ok(Event::End(ref e)) => {
                let tag_name = String::from_utf8_lossy(e.name().as_ref()).to_string();
                if tag_name == "item" && in_item {
                    if !title.is_empty() && !link.is_empty() {
                        items.push(RssItem {
                            title: title.trim().to_string(),
                            link: link.trim().to_string(),
                            pub_date: if pub_date.trim().is_empty() {
                                None
                            } else {
                                Some(pub_date.trim().to_string())
                            },
                        });
                    }
                    in_item = false;
                }
                current_tag.clear();
            }
            Ok(Event::Eof) => break,
            Err(error) => {
                return Err(DiscoveryError::ParseError(format!(
                    "XML parse error at position {}: {error}",
                    reader.error_position()
                )));
            }
            _ => {}
        }
    }

    Ok(items)
}

/// Returns the item field the current element's text belongs to, if any.
fn item_field<'a>(
    tag: &str,
    title: &'a mut String,
    link: &'a mut String,
    pub_date: &'a mut String,
) -> Option<&'a mut String> {
    match tag {
        "title" => Some(title),
        "link" => Some(link),
        "pubDate" => Some(pub_date),
        _ => None,
    }
}

/// Appends a decoded entity or character reference (`&amp;`, `&#8217;`, ...).
/// quick-xml reports references as their own events; a reference it cannot
/// resolve is kept verbatim so no text is lost.
fn push_reference(field: &mut String, reference: &quick_xml::events::BytesRef<'_>) {
    if let Ok(Some(ch)) = reference.resolve_char_ref() {
        field.push(ch);
        return;
    }
    let name = reference.decode().unwrap_or_default();
    match quick_xml::escape::resolve_predefined_entity(&name) {
        Some(value) => field.push_str(value),
        None => {
            field.push('&');
            field.push_str(&name);
            field.push(';');
        }
    }
}
