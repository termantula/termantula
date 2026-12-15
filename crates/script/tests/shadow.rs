//! Shadow trees as scripts see them: `attachShadow`, `ShadowRoot`,
//! `<slot>` and shadow roots declared in the page. The expected results
//! are what Chromium gives.

use dom::Document;
use termantula_script::{Level, Scripts};

/// What the console was told after `script` ran on `html`, errors marked
/// `!`.
fn console(html: &str, script: &str) -> Vec<String> {
    let mut document = Document::parse_with_scripting(html, true);
    let mut scripts = Scripts::new().expect("engine");
    let _ = scripts.run(script, "test.js", &mut document);
    scripts
        .take_messages()
        .into_iter()
        .map(|message| match message.level {
            Level::Error => format!("!{}", message.first_line()),
            _ => message.text,
        })
        .collect()
}

#[test]
fn elements_get_shadow_roots_with_slots() {
    assert_eq!(
        console(
            "<div id=host><span slot=title id=t>T</span>text<b id=b>B</b></div><img id=i>",
            "const host = document.getElementById('host');
             const root = host.attachShadow({ mode: 'open' });
             console.log(root instanceof ShadowRoot, root instanceof DocumentFragment, root.nodeType,
                 root.mode, root.host === host, host.shadowRoot === root);
             root.innerHTML = '<p id=inner>Inside <slot name=title></slot>|<slot id=def></slot></p>';
             console.log(root.innerHTML);
             const inner = root.getElementById('inner');
             console.log(inner.isConnected, inner.getRootNode() === root,
                 inner.getRootNode({ composed: true }) === document, document.getElementById('inner'));
             console.log(inner.parentNode === root, inner.parentElement, document.contains(inner),
                 host.textContent, root.textContent);
             const slots = root.querySelectorAll('slot');
             console.log(slots[0].assignedNodes().map((n) => n.id || n.textContent).join(','),
                 slots[1].assignedNodes().map((n) => n.id || n.textContent).join(','));
             console.log(slots[1].assignedElements().length,
                 document.getElementById('t').assignedSlot === slots[0],
                 host.childNodes[1].assignedSlot === slots[1]);
             try { host.attachShadow({ mode: 'open' }); } catch (e) { console.log(e.name); }
             try { document.getElementById('i').attachShadow({ mode: 'open' }); } catch (e) { console.log(e.name); }
             try { document.createElement('div').attachShadow({}); } catch (e) { console.log(e.name); }
             const closed = document.createElement('my-closed');
             const hidden = closed.attachShadow({ mode: 'closed' });
             console.log(closed.shadowRoot, hidden.mode, Object.prototype.toString.call(hidden));
             try { root.appendChild(host); } catch (e) { console.log(e.name); }
             console.log(host.querySelector('p'), root.querySelector('p') === inner, inner.closest('div'));",
        ),
        [
            "true true 11 open true true",
            "<p id=\"inner\">Inside <slot name=\"title\"></slot>|<slot id=\"def\"></slot></p>",
            "true true true null",
            "true null false TtextB Inside |",
            "t text,b",
            "1 true true",
            "NotSupportedError",
            "NotSupportedError",
            "TypeError",
            "null closed [object ShadowRoot]",
            "HierarchyRequestError",
            "null true null",
        ]
    );
}

#[test]
fn shadow_roots_can_be_declared_in_the_page() {
    assert_eq!(
        console(
            "<div id=d><template shadowrootmode=open><i>declared</i><slot></slot></template>light</div>\
             <template id=t shadowrootmode=open>x</template>",
            "const d = document.getElementById('d');
             console.log(d.shadowRoot !== null, d.shadowRoot && d.shadowRoot.innerHTML, d.innerHTML,
                 d.children.length);
             const again = d.attachShadow({ mode: 'open' });
             console.log(again === d.shadowRoot, again.innerHTML === '');
             // Not in innerHTML.
             const div = document.createElement('div');
             div.innerHTML = '<p><template shadowrootmode=open>no</template></p>';
             console.log(div.firstChild.shadowRoot, div.innerHTML);
             // The second template became the body's shadow root.
             console.log(document.getElementById('t') !== null);",
        ),
        [
            "true <i>declared</i><slot></slot> light 0",
            "true true",
            "null <p><template shadowrootmode=\"open\">no</template></p>",
            "false",
        ]
    );
}

#[test]
fn copies_and_nested_slots() {
    assert_eq!(
        console(
            "<div id=c></div>",
            "const c = document.getElementById('c');
             c.attachShadow({ mode: 'open', clonable: true }).innerHTML = '<b>copied</b>';
             const copy = c.cloneNode(false);
             console.log(copy.shadowRoot && copy.shadowRoot.innerHTML, copy.shadowRoot.clonable);
             const d = document.createElement('div');
             d.attachShadow({ mode: 'open' }).innerHTML = 'x';
             console.log(d.cloneNode(true).shadowRoot);
             const outer = document.createElement('div');
             const outerRoot = outer.attachShadow({ mode: 'open' });
             outerRoot.innerHTML = '<slot></slot>';
             const nested = document.createElement('div');
             outer.append(nested);
             const nestedRoot = nested.attachShadow({ mode: 'open' });
             nestedRoot.innerHTML = '<slot id=inner></slot>';
             nested.append(document.createTextNode('deep'));
             console.log(outerRoot.firstChild.assignedNodes({ flatten: true }).length,
                 nestedRoot.firstChild.assignedNodes({ flatten: true })[0].textContent);
             const lone = document.createElement('slot');
             lone.textContent = 'fallback';
             console.log(lone.assignedNodes().length, lone.assignedNodes({ flatten: true }).length);",
        ),
        ["<b>copied</b> true", "null", "1 deep", "0 0"]
    );
}

#[test]
fn custom_elements_inside_shadow_trees_are_connected() {
    assert_eq!(
        console(
            "<outer-box></outer-box>",
            "customElements.define('inner-box', class extends HTMLElement {
                 connectedCallback() { console.log('inner connected', this.isConnected); }
             });
             customElements.define('outer-box', class extends HTMLElement {
                 connectedCallback() {
                     const root = this.attachShadow({ mode: 'open' });
                     root.innerHTML = '<inner-box></inner-box>';
                     console.log('outer connected');
                 }
             });
             const detached = document.createElement('div');
             detached.attachShadow({ mode: 'open' }).innerHTML = '<inner-box></inner-box>';
             console.log('appending');
             document.body.append(detached);",
        ),
        [
            "inner connected true",
            "outer connected",
            "appending",
            "inner connected true",
        ]
    );
}
