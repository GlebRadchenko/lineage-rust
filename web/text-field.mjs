// An input method composes only in a text field, never on a canvas. So a field that nobody sees has the keyboard
// while a text field of the game has the focus. The game still gets the keys from `keydown`; only the texts that
// no single key gives come from here.
export class TextField {
    wanted=false;
    typed='';
    constructor(field,canvas,{compose,commit}) {
        this.field=field;
        this.canvas=canvas;
        canvas.addEventListener('focus',()=>{if (this.wanted) field.focus({preventScroll:true});});
        const composing=event=>compose(event.data || '');
        field.addEventListener('compositionstart',composing);
        field.addEventListener('compositionupdate',composing);
        field.addEventListener('compositionend',event=>{
            compose('');
            if (event.data) commit(event.data);
        });
        field.addEventListener('input',event=>{
            // Safari and Firefox send the committed text once more as an input.
            if (event.isComposing || /Composition/.test(event.inputType)) return;
            if (event.data && event.data!==this.typed) commit(event.data);
            this.typed='';
            field.value='';
        });
    }
    get playing() {
        const active=this.canvas.ownerDocument.activeElement;
        return active===this.canvas || active===this.field;
    }
    // Where the caret of the game is, [x, y, height]; nothing when no text field has the focus.
    place(caret) {
        this.wanted=Boolean(caret);
        const active=this.canvas.ownerDocument.activeElement;
        if (!caret) {
            if (active===this.field) this.canvas.focus({preventScroll:true});
            return;
        }
        const [x,y,height]=caret;
        Object.assign(this.field.style,{left:`${x}px`,top:`${y}px`,height:`${height}px`});
        if (active===this.canvas) this.field.focus({preventScroll:true});
    }
    // Whether a pressed key belongs to the input method: it composes, or it is a dead key or a letter of AltGr.
    takes(event) {
        this.typed='';
        if (event.isComposing || event.keyCode===229) return true;
        if (event.target===this.field && (event.key==='Dead' || event.key.length===1 && event.getModifierState('AltGraph'))) return true;
        this.typed=event.key;
        return false;
    }
}
