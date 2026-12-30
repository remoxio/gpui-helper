// The test page's editor: a mail quoted as it came, everything around and inside it editable.
window.openReply = (header, mail) => {
    // Parsed apart from the page, so nothing in it loads or runs before it is cleaned.
    const doc = new DOMParser().parseFromString(mail, 'text/html');
    doc.querySelectorAll('script,link,meta,base,iframe,frame,object,embed,form,noscript').forEach(e => e.remove());
    doc.querySelectorAll('*').forEach(e => {
        for (const { name, value } of [...e.attributes])
            if (/^on/i.test(name) || /^\s*javascript:/i.test(value)) e.removeAttribute(name);
    });
    // The mail's own styles stay inside its quote.
    const css = [...doc.querySelectorAll('style')].map(e => { e.remove(); return e.textContent; }).join('\n');
    const editor = document.getElementById('editor');
    editor.innerHTML = '<p><br></p><div class="header"></div><blockquote><div class="original"></div></blockquote>';
    editor.querySelector('.header').textContent = header;
    const original = editor.querySelector('.original');
    original.style.cssText = doc.body.style.cssText;
    if (doc.body.bgColor) original.style.backgroundColor = doc.body.bgColor;
    const style = document.createElement('style');
    style.textContent = `@scope (.original) { ${css.replace(/(^|[\s,}])body(?=[\s,{.:])/g, '$1:scope')} }`;
    document.head.append(style);
    original.append(...doc.body.childNodes);
    window.asReceived = original.innerHTML;
    editor.focus();
    getSelection().collapse(editor.firstChild, 0);
    document.execCommand('styleWithCSS', false, true);
};
window.report = () => {
    const editor = document.getElementById('editor');
    const original = editor.querySelector('.original');
    const pictures = [...editor.querySelectorAll('img')].map(i => i.naturalWidth);
    gpuiWeb(JSON.stringify({
        text: editor.innerText.slice(0, 200), unchanged: original?.innerHTML === window.asReceived,
        pictures, hostile: !!window.hostile, html: editor.innerHTML,
    }));
};
