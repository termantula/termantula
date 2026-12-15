//! Real libraries running on our DOM, from copies kept in `tests/vendor`
//! (tests never use the network): what they use when they load, and what
//! pages use them for.

use dom::Document;
use termantula_script::{Level, Scripts};

/// jQuery 3.7.1, as published (MIT licence, see its first line).
const JQUERY: &str = include_str!("vendor/jquery-3.7.1.min.js");

/// Runs jQuery, then `script`, on `html`, and returns the document and
/// what the console was told (errors marked `!`).
fn with_jquery(html: &str, script: &str) -> (Document, Vec<String>) {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(JQUERY, "jquery.js", &mut document);
    let _ = scripts.run(script, "test.js", &mut document);
    let console = scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect();
    (document, console)
}

#[test]
fn jquery_loads() {
    let (_, console) = with_jquery(
        "<body>",
        "console.log(typeof $, $ === jQuery, $.fn.jquery);",
    );
    assert_eq!(console, ["function true 3.7.1"]);
}

#[test]
fn jquery_reads_and_changes_the_page() {
    let (document, console) = with_jquery(
        "<ul id=list><li class=a>one</li><li>two</li></ul><p id=p>x</p><button id=b>B</button>",
        "console.log($('#list li').text(), $('#list').html());
         $('li').addClass('x y');
         $('#list').append('<li>three <b>3</b></li>');
         const seen = [];
         $('#list').find('li').each(function (i) { seen.push(i + $(this).text()); });
         console.log(seen.join(','), $('li b').closest('ul').attr('id'));
         let clicks = 0;
         $('#b').on('click', () => clicks++);
         $('#b').trigger('click');
         $('#b')[0].click();
         $('body').append('<input id=i value=v>');
         $('#i').val('typed');
         $('#p').data('k', 1).wrap('<div class=w></div>');
         $('li.a').remove();
         console.log(clicks, $('#i').val(), $('#p').data('k'), $('.w').length,
             $.parseHTML('<i>a</i><b>b</b>').length);",
    );
    assert_eq!(
        console,
        [
            "onetwo <li class=\"a\">one</li><li>two</li>",
            "0one,1two,2three 3 list",
            "2 typed 1 1 2",
        ]
    );
    let list = document.element_by_id("list").expect("list");
    assert_eq!(
        document.inner_html(list),
        // The third was added after the classes were.
        "<li class=\"x y\">two</li><li>three <b>3</b></li>"
    );
}

/// jQuery's showing and hiding, sizes and `:visible` read the styles and
/// layout the browser works out.
#[test]
fn jquery_shows_hides_and_measures_elements() {
    let (_, console) = with_jquery(
        "<style>.box { width: 120px; padding: 0 8px; } .gone { display: none }</style>\
         <div id=a class=box>A</div><p id=b class=gone>B</p><span id=c>C</span>",
        "console.log($('#a').css('width'), $('#a').width(), $('#a').outerWidth(),
             $('#a').css('display'), $('#b').css('display'));
         console.log($('#a').is(':visible'), $('#b').is(':visible'), $('#c').is(':visible'),
             $(':hidden', 'body').length);
         $('#a').hide();
         console.log($('#a').css('display'), $('#a').is(':visible'), $('#a').attr('style'));
         $('#a').show();
         $('#b').show();
         console.log($('#a').css('display'), $('#b').css('display'), $('#b').is(':visible'));
         $('#a').toggle();
         console.log($('#a').is(':hidden'));
         const offset = $('#c').offset();
         console.log(typeof offset.top, offset.top >= 0, $(window).scrollTop());",
    );
    assert_eq!(
        console,
        [
            "120px 120 136 block none",
            "true false true 1",
            "none false display: none",
            "block block true",
            "true",
            "number true 0"
        ]
    );
}
