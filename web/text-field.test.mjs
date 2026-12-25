import assert from 'node:assert/strict';
import test from 'node:test';
import {TextField} from './text-field.mjs';

function page() {
    const document={activeElement:null};
    const element=()=>Object.assign(new EventTarget(),{ownerDocument:document,style:{},value:'',focus() {
        if (document.activeElement===this) return;
        document.activeElement=this;
        this.dispatchEvent(new Event('focus'));
    }});
    const [canvas,field,sent]=[element(),element(),[]];
    const text=new TextField(field,canvas,{compose:text=>sent.push(['compose',text]),commit:text=>sent.push(['commit',text])});
    const send=(type,values)=>field.dispatchEvent(Object.assign(new Event(type),values));
    const key=(key,values={})=>text.takes({key,keyCode:0,target:document.activeElement,getModifierState:()=>false,...values});
    canvas.focus();
    return {document,canvas,field,sent,text,send,key};
}

test('the field has the keyboard only while the game wants a text',()=>{
    const {document,canvas,field,text}=page();
    text.place([40,50,12]);
    assert.equal(document.activeElement,field);
    assert.deepEqual(field.style,{left:'40px',top:'50px',height:'12px'});
    canvas.focus();
    assert.equal(document.activeElement,field,'a press on the canvas leaves the keyboard to the field');
    assert.ok(text.playing);
    text.place(undefined);
    assert.equal(document.activeElement,canvas);
    canvas.focus();
    assert.equal(document.activeElement,canvas);
    document.activeElement=null;
    text.place([1,2,3]);
    assert.equal(document.activeElement,null,'another field of the page keeps the keyboard');
    assert.ok(!text.playing);
});

test('a composition is shown and its text comes once',()=>{
    const {sent,text,send,key}=page();
    text.place([0,0,12]);
    assert.ok(key('Process',{keyCode:229}));
    send('compositionstart',{data:''});
    send('compositionupdate',{data:'\u{3131}'});
    send('input',{data:'\u{3131}',inputType:'insertCompositionText',isComposing:true});
    send('compositionupdate',{data:'\u{ac00}'});
    // Safari sends this before the end, Firefox sends insertCompositionText after it
    send('input',{data:'\u{ac00}',inputType:'insertFromComposition',isComposing:false});
    send('compositionend',{data:'\u{ac00}'});
    send('input',{data:'\u{ac00}',inputType:'insertCompositionText',isComposing:false});
    assert.deepEqual(sent,[['compose',''],['compose','\u{3131}'],['compose','\u{ac00}'],['compose',''],['commit','\u{ac00}']]);
});

test('a letter that the game took as a key does not come again',()=>{
    const {sent,text,send,key}=page();
    text.place([0,0,12]);
    assert.ok(!key('a'));
    send('input',{data:'a',inputType:'insertText'});
    assert.deepEqual(sent,[]);
    // a picture from the panel of the system has no key
    send('input',{data:'\u{263a}',inputType:'insertText'});
    assert.ok(key('Dead'));
    assert.ok(key('@',{getModifierState:name=>name==='AltGraph'}));
    send('input',{data:'@',inputType:'insertText'});
    assert.deepEqual(sent,[['commit','\u{263a}'],['commit','@']]);
    text.place(undefined);
    assert.ok(!key('Dead'),'without a text field the key is a key of the game');
});
