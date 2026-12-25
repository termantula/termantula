//! Sending forms: working out where a form goes, how, and with what.
//! See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#form-submission-algorithm>

use dom::{ButtonKind, Control, FormEntry, NodeId};
use net::Post;
use url::Url;
use url::form_urlencoded;

use crate::{Navigation, Page};

/// A form ready to send: the request to make for it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Submission {
    /// Where it goes. For a GET form, the data is in its query.
    pub url: Url,
    /// For a POST form, the data to send.
    pub post: Option<Post>,
}

/// Why a form could not be sent.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SubmitError {
    /// Control `NodeId` is `required` but empty or unchecked.
    Required(NodeId),
    /// The form can't be sent, for the reason given, such as a `mailto:`
    /// action.
    Unsupported(String),
}

impl Page {
    /// The request that pressing `submitter`, a submit button, makes. `None`
    /// if it is not a submit button in a form.
    pub fn submit(&self, submitter: NodeId) -> Option<Result<Submission, SubmitError>> {
        let document = &self.document;
        if document.control(submitter) != Some(Control::Button(ButtonKind::Submit))
            || document.is_disabled(submitter)
        {
            return None;
        }
        let form = document.form_owner(submitter)?;
        Some(self.submission(form, Some(submitter), true))
    }

    /// The request that pressing Enter in text field `field` makes, if it
    /// sends its form: when the form has no other text field, as with a
    /// search box. It is sent as if its first submit button was pressed.
    /// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#implicit-submission>
    ///
    /// If the page's scripts run, they hear of it first, as a click on
    /// that button (or with none, the form's `submit` event), and may
    /// cancel it: then this is `None`, and the page may have changed.
    pub fn submit_from_field(&mut self, field: NodeId) -> Option<Result<Submission, SubmitError>> {
        let document = &self.document;
        if !matches!(
            document.control(field),
            Some(Control::Text | Control::Password)
        ) {
            return None;
        }
        let form = document.form_owner(field)?;
        let fields = document
            .form_controls(form)
            .into_iter()
            .filter(|&id| {
                matches!(
                    document.control(id),
                    Some(Control::Text | Control::Password)
                )
            })
            .count();
        if fields > 1 {
            return None;
        }
        let button = document.default_button(form);
        if button.is_some_and(|button| document.is_disabled(button)) {
            return None;
        }
        let Some(engine) = &mut self.scripts else {
            return Some(self.submission(form, button, true));
        };
        match button {
            Some(button) => {
                self.click(button);
            }
            None => {
                engine.submit(form, &mut self.document);
                self.after_scripts();
            }
        }
        // Somewhere else the scripts asked to go is left for the viewer.
        match self.navigation.take() {
            Some(Navigation::Form(result)) => Some(result),
            other => {
                self.navigation = other;
                None
            }
        }
    }

    /// The request for sending `form`, by `submitter` if a button sends it.
    /// Its controls are checked first if `validate` (and it doesn't say
    /// not to).
    pub(crate) fn submission(
        &self,
        form: NodeId,
        submitter: Option<NodeId>,
        validate: bool,
    ) -> Result<Submission, SubmitError> {
        let document = &self.document;
        // A submit button's `formaction` (and so on) wins over the form's
        // `action`.
        let attribute = |name: &str| {
            let element = |id: NodeId| document.node(id).as_element();
            submitter
                .and_then(element)
                .and_then(|button| button.attribute(&format!("form{name}")))
                .or_else(|| element(form).and_then(|form| form.attribute(name)))
                .map(str::trim)
        };

        if validate
            && attribute("novalidate").is_none()
            && let Some(control) = document.missing_required(form)
        {
            return Err(SubmitError::Required(control));
        }

        // No action, or an empty one, means this page.
        let base = paint::document_base_url(document, &self.url);
        let mut url = match attribute("action").filter(|action| !action.is_empty()) {
            Some(action) => base
                .join(action)
                .map_err(|_| SubmitError::Unsupported(format!("Not a valid address: {action}")))?,
            None => self.url.clone(),
        };
        if !matches!(url.scheme(), "http" | "https" | "file") {
            return Err(SubmitError::Unsupported(format!(
                "Forms that send to {}: are not supported",
                url.scheme()
            )));
        }

        let entries = document.form_data(form, submitter);
        let method = attribute("method").unwrap_or_default();
        if method.eq_ignore_ascii_case("dialog") {
            return Err(SubmitError::Unsupported(
                "This form closes a dialog, which needs JavaScript".to_string(),
            ));
        }
        if !method.eq_ignore_ascii_case("post") {
            // GET: the data replaces the action's query.
            url.set_query(Some(&urlencoded(&entries)));
            return Ok(Submission { url, post: None });
        }

        let enctype = attribute("enctype").unwrap_or_default();
        let post = if enctype.eq_ignore_ascii_case("multipart/form-data") {
            multipart(&entries)
        } else if enctype.eq_ignore_ascii_case("text/plain") {
            Post {
                body: plain_text(&entries).into_bytes(),
                content_type: "text/plain;charset=UTF-8".to_string(),
            }
        } else {
            Post {
                body: urlencoded(&entries).into_bytes(),
                content_type: "application/x-www-form-urlencoded".to_string(),
            }
        };
        Ok(Submission {
            url,
            post: Some(post),
        })
    }
}

/// Line breaks in names and values are sent as CR LF.
/// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#converting-an-entry-list-to-a-list-of-name-value-pairs>
fn crlf(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .replace('\n', "\r\n")
}

/// `entries` as `name=value&name=value`, the encoding of URL queries.
/// See <https://url.spec.whatwg.org/#concept-urlencoded-serializer>
fn urlencoded(entries: &[FormEntry]) -> String {
    let mut serializer = form_urlencoded::Serializer::new(String::new());
    for entry in entries {
        serializer.append_pair(&crlf(&entry.name), &crlf(&entry.value));
    }
    serializer.finish()
}

/// `entries` as `name=value` lines, for `enctype=text/plain`.
/// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#text/plain-encoding-algorithm>
fn plain_text(entries: &[FormEntry]) -> String {
    entries
        .iter()
        .map(|entry| format!("{}={}\r\n", crlf(&entry.name), crlf(&entry.value)))
        .collect()
}

/// `entries` as a `multipart/form-data` body: one part per entry, between
/// boundary lines. A file input sends an empty file.
/// See <https://html.spec.whatwg.org/multipage/form-control-infrastructure.html#multipart/form-data-encoding-algorithm>
fn multipart(entries: &[FormEntry]) -> Post {
    // The boundary must not appear in the data: make it longer until it
    // doesn't.
    let mut boundary = "----TermantulaFormBoundary".to_string();
    while entries
        .iter()
        .any(|entry| entry.name.contains(&boundary) || entry.value.contains(&boundary))
    {
        boundary.push('x');
    }
    // Quotes and line breaks in names are escaped, as browsers do.
    let escape = |name: &str| {
        name.replace('\n', "%0A")
            .replace('\r', "%0D")
            .replace('"', "%22")
    };
    let mut body = String::new();
    for entry in entries {
        body.push_str(&format!("--{boundary}\r\n"));
        let name = escape(&crlf(&entry.name));
        if entry.file {
            body.push_str(&format!(
                "Content-Disposition: form-data; name=\"{name}\"; filename=\"{}\"\r\n\
                 Content-Type: application/octet-stream\r\n\r\n\r\n",
                escape(&entry.value)
            ));
        } else {
            body.push_str(&format!(
                "Content-Disposition: form-data; name=\"{name}\"\r\n\r\n{}\r\n",
                crlf(&entry.value)
            ));
        }
    }
    body.push_str(&format!("--{boundary}--\r\n"));
    Post {
        body: body.into_bytes(),
        content_type: format!("multipart/form-data; boundary={boundary}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Viewport;

    fn page(html: &str) -> Page {
        let url = Url::parse("https://example.com/dir/page?old=1").expect("valid URL");
        Page::from_html(html, url, Viewport::default())
    }

    /// The form controls of `page` that can be selected, in order.
    fn controls(page: &Page) -> Vec<NodeId> {
        page.paint(80)
            .links
            .iter()
            .filter_map(|link| match link.target {
                paint::Target::Control(node) => Some(node),
                paint::Target::Url { .. } => None,
            })
            .collect()
    }

    /// What pressing control `index` of `page` sends, as text: the URL,
    /// then for a POST its content type and body.
    fn sent_by(page: &Page, index: usize) -> String {
        match page.submit(controls(page)[index]) {
            Some(Ok(Submission { url, post: None })) => url.to_string(),
            Some(Ok(Submission {
                url,
                post: Some(post),
            })) => format!(
                "{url}\n{}\n{}",
                post.content_type,
                String::from_utf8_lossy(&post.body)
            ),
            Some(Err(error)) => format!("{error:?}"),
            None => "nothing".to_string(),
        }
    }

    #[test]
    fn get_forms_put_their_data_in_the_query() {
        let page = page(
            "<form action=search#top><input name=q value='hairy spiders'>\
             <input name=n value='a&b=c'><input type=submit></form>",
        );
        assert_eq!(
            sent_by(&page, 2),
            "https://example.com/dir/search?q=hairy+spiders&n=a%26b%3Dc#top"
        );
    }

    #[test]
    fn no_action_means_this_page_without_its_query() {
        let page = page("<form><input name=q value=x><button>Go</button></form>");
        assert_eq!(sent_by(&page, 1), "https://example.com/dir/page?q=x");
    }

    #[test]
    fn post_forms_send_their_data_in_the_body() {
        let page = page(
            "<form method=POST action=/login><input name=user value=me>\
             <textarea name=t>a\nb</textarea><input type=submit name=go value=Go></form>",
        );
        assert_eq!(
            sent_by(&page, 2),
            "https://example.com/login\n\
             application/x-www-form-urlencoded\n\
             user=me&t=a%0D%0Ab&go=Go"
        );
    }

    #[test]
    fn buttons_can_override_the_form() {
        let page = page(
            "<form action=/a><input name=q value=x>\
             <button formaction=/b formmethod=post>B</button></form>",
        );
        assert_eq!(
            sent_by(&page, 1),
            "https://example.com/b\napplication/x-www-form-urlencoded\nq=x"
        );
    }

    #[test]
    fn other_encodings() {
        let page = page(
            "<form method=post enctype=text/plain><input name=a value=1>\
             <input name=b value=2><button>Go</button></form>\
             <form method=post enctype=multipart/form-data><input name=a value=1>\
             <input type=file name=f><button>Go</button></form>",
        );
        assert_eq!(
            sent_by(&page, 2),
            "https://example.com/dir/page?old=1\ntext/plain;charset=UTF-8\na=1\r\nb=2\r\n"
        );
        assert_eq!(
            sent_by(&page, 5),
            "https://example.com/dir/page?old=1\n\
             multipart/form-data; boundary=----TermantulaFormBoundary\n\
             ------TermantulaFormBoundary\r\n\
             Content-Disposition: form-data; name=\"a\"\r\n\r\n1\r\n\
             ------TermantulaFormBoundary\r\n\
             Content-Disposition: form-data; name=\"f\"; filename=\"\"\r\n\
             Content-Type: application/octet-stream\r\n\r\n\r\n\
             ------TermantulaFormBoundary--\r\n"
        );
    }

    #[test]
    fn required_fields_must_be_filled_in() {
        let mut page = page(
            "<form><input name=a required><select name=s required>\
             <option value=''>Choose<option>One</select><button>Go</button></form>\
             <form novalidate><input name=b required><button>Go</button></form>",
        );
        let ids = controls(&page);
        assert_eq!(
            sent_by(&page, 2),
            format!("{:?}", SubmitError::Required(ids[0]))
        );
        page.set_value(ids[0], "filled");
        assert_eq!(
            sent_by(&page, 2),
            format!("{:?}", SubmitError::Required(ids[1]))
        );
        let one = page.document.select_options(ids[1])[1].node;
        page.choose_option(ids[1], one);
        assert_eq!(
            sent_by(&page, 2),
            "https://example.com/dir/page?a=filled&s=One"
        );
        assert_eq!(
            sent_by(&page, 4),
            "https://example.com/dir/page?b=",
            "novalidate"
        );
    }

    #[test]
    fn mailto_forms_are_not_sent() {
        let page = page("<form action=mailto:a@example.com><button>Go</button></form>");
        assert_eq!(
            sent_by(&page, 0),
            "Unsupported(\"Forms that send to mailto: are not supported\")"
        );
    }

    #[test]
    fn only_submit_buttons_in_forms_send() {
        let page = page(
            "<form><button type=button>A</button><button disabled>B</button></form>\
             <button>Outside</button>",
        );
        let ids = controls(&page);
        assert_eq!(ids.len(), 2, "the disabled button can't be selected");
        assert_eq!(page.submit(ids[0]), None);
        assert_eq!(page.submit(ids[1]), None);
    }

    #[test]
    fn enter_sends_a_form_with_one_text_field() {
        let mut page = page(
            "<form action=/search><input name=q value=x><input type=checkbox name=c checked>\
             <input type=submit name=go value=Go></form>\
             <form><input name=user><input type=password name=pw></form>\
             <form action=/plain><input name=only></form>",
        );
        let ids = controls(&page);
        let url = |result: Option<Result<Submission, SubmitError>>| {
            result.and_then(Result::ok).map(|sent| sent.url.to_string())
        };
        assert_eq!(
            url(page.submit_from_field(ids[0])).as_deref(),
            Some("https://example.com/search?q=x&c=on&go=Go"),
            "as if its submit button were pressed"
        );
        assert_eq!(page.submit_from_field(ids[3]), None, "two fields");
        assert_eq!(page.submit_from_field(ids[4]), None, "two fields");
        assert_eq!(
            url(page.submit_from_field(ids[5])).as_deref(),
            Some("https://example.com/plain?only=")
        );
        assert_eq!(page.submit_from_field(ids[1]), None, "not a text field");
    }

    /// A page with `html` whose scripts run.
    fn scripted(html: &str) -> Page {
        let url = Url::parse("https://example.com/dir/page").expect("valid URL");
        let viewport = Viewport {
            scripting: true,
            ..Viewport::default()
        };
        Page::from_html(html, url, viewport)
    }

    /// The form a page's scripts asked to send, if that is where they
    /// asked to go.
    fn form(navigation: Option<Navigation>) -> Option<Result<Submission, SubmitError>> {
        match navigation? {
            Navigation::Form(result) => Some(result),
            other => panic!("not a form: {other:?}"),
        }
    }

    /// Where a request to send a form goes, or the control that stopped it.
    fn sent(navigation: Option<Result<Submission, SubmitError>>) -> Option<Result<String, NodeId>> {
        match navigation? {
            Ok(submission) => Some(Ok(submission.url.to_string())),
            Err(SubmitError::Required(control)) => Some(Err(control)),
            Err(SubmitError::Unsupported(message)) => panic!("{message}"),
        }
    }

    #[test]
    fn scripts_send_forms_through_the_page() {
        // Their `submit` listener changes what is sent.
        let mut page = scripted(
            "<form action=/search id=f><input name=q value=x id=q>\
             <button name=go value=1>Go</button></form>\
             <script>document.getElementById('f').addEventListener('submit', () => {\
               document.getElementById('q').value = 'from script'; });</script>",
        );
        assert_eq!(page.take_navigation(), None);
        let button = controls(&page)[1];
        assert!(page.click(button).go_on);
        assert_eq!(
            sent(form(page.take_navigation())),
            Some(Ok(
                "https://example.com/search?q=from+script&go=1".to_string()
            ))
        );
        assert_eq!(page.take_navigation(), None);
    }

    #[test]
    fn forms_sent_as_the_page_loads_are_waiting() {
        // `submit()` doesn't check the form, as pages that pass you on to
        // another site rely on.
        let mut page = scripted(
            "<body onload='document.forms[0].submit()'>\
             <form method=post action=https://other.example/login>\
             <input type=hidden name=token value=abc><input name=x required></form>",
        );
        let navigation = form(page.take_navigation());
        assert!(
            matches!(&navigation, Some(Ok(Submission { url, post: Some(_) }))
                if url.as_str() == "https://other.example/login"),
            "{navigation:?}"
        );
    }

    #[test]
    fn enter_with_scripts_clicks_the_button_or_fires_submit() {
        let mut page = scripted(
            "<form action=/a><input name=q><button onclick='return false'>Go</button></form>\
             <form action=/b onsubmit='this.elements[0].value += \"!\"'><input name=q value=hi></form>\
             <form action=/c><input name=q required></form>",
        );
        let ids = controls(&page);
        assert_eq!(
            page.submit_from_field(ids[0]),
            None,
            "the click was cancelled"
        );
        assert_eq!(
            sent(page.submit_from_field(ids[2])),
            Some(Ok("https://example.com/b?q=hi%21".to_string()))
        );
        assert_eq!(sent(page.submit_from_field(ids[3])), Some(Err(ids[3])));
    }

    #[test]
    fn scripts_reset_forms() {
        let mut page = scripted("<form><input value=start><input type=reset></form>");
        let ids = controls(&page);
        page.set_value(ids[0], "typed");
        assert!(page.click(ids[1]).changed);
        assert_eq!(page.document.value(ids[0]), "start");
    }
}
