import test from 'node:test';
import assert from 'node:assert/strict';
import {PointerDelta,decodeCursor,CursorBank,TouchGestures,copyShortcut} from './pointer.mjs';

const recorder=()=>{
    const sent=[];
    const touches=new TouchGestures((...values)=>sent.push(values),(x,y,notches)=>sent.push(['wheel',x,y,notches]));
    return {sent,touches};
};

test('a tap clicks with the left button where the finger landed',()=>{
    const {sent,touches}=recorder();
    touches.handle('down',1,50,60);
    touches.handle('move',1,53,62);
    touches.handle('up',1,53,62);
    assert.deepEqual(sent.map(([kind,x,y,,,buttons,button])=>[kind,x,y,buttons,button]),[['move',50,60,0,-1],['down',50,60,1,0],['up',50,60,0,0]]);
});

test('a moving finger drags with the left button and holds the right one for the camera',()=>{
    const {sent,touches}=recorder();
    touches.handle('down',1,50,60);
    touches.handle('move',1,80,60);
    touches.handle('up',1,90,60);
    const kinds=sent.map(([kind,,,dx,,buttons,button])=>[kind,dx,buttons,button]);
    assert.deepEqual(kinds,[['move',0,0,-1],['move',0,0,-1],['down',0,2,0],['move',30,2,-1],['move',10,2,-1],['up',0,0,0]]);
});

test('two fingers drag the camera with the right button and their spread zooms',()=>{
    const {sent,touches}=recorder();
    touches.handle('down',1,100,100);
    touches.handle('down',2,200,100);
    touches.handle('move',2,248,100);
    touches.handle('up',1,100,100);
    touches.handle('move',2,300,100);
    touches.handle('up',2,300,100);
    const down=sent.find(([kind])=>kind==='down');
    assert.deepEqual([down[1],down[2],down[6]],[150,100,2]);
    const drag=sent.find(([kind,,,,,buttons])=>kind==='move' && buttons===2);
    assert.deepEqual([drag[1],drag[3]],[174,24]);
    assert.deepEqual(sent.find(([kind])=>kind==='wheel'),['wheel',174,100,1]);
    assert.deepEqual(sent.filter(([kind])=>kind==='up').map(([,,,,,,button])=>button),[2]);
});

test('a long press right-clicks once and the finger then does nothing',async()=>{
    const {sent,touches}=recorder();
    touches.handle('down',1,50,60);
    await new Promise(resolve=>setTimeout(resolve,550));
    touches.handle('move',1,90,60);
    touches.handle('up',1,90,60);
    assert.deepEqual(sent.filter(([kind])=>kind!=='move').map(([kind,,,,,,button])=>[kind,button]),[['down',2],['up',2]]);
});

test('drag starts at press and uses canvas coordinates regardless of browser movement units',()=>{
    const pointer=new PointerDelta();
    assert.deepEqual(pointer.update('down',100,80),[0,0]);
    assert.deepEqual(pointer.update('move',110,75),[10,-5]);
    assert.deepEqual(pointer.update('move',110.5,75.25),[0.5,0.25]);
    assert.deepEqual(pointer.update('up',110.5,75.25),[0,0]);
    pointer.update('cancel',0,0);
    assert.deepEqual(pointer.update('move',200,150),[0,0]);
    pointer.update('leave',200,150);
    assert.deepEqual(pointer.update('move',300,250),[0,0]);
});

test('cursor transport preserves RGBA and little-endian hotspot with a sliced buffer',()=>{
    const buffer=new Uint8Array(22);
    const bytes=buffer.subarray(3,19);
    bytes.set([2,0,1,0,1,0,0,0,255,0,0,255,0,255,0,0]);
    const cursor=decodeCursor(bytes);
    assert.equal(cursor.width,2);
    assert.equal(cursor.height,1);
    assert.deepEqual(cursor.hotspot,[1,0]);
    assert.deepEqual([...cursor.rgba],[255,0,0,255,0,255,0,0]);
    assert.throws(()=>decodeCursor(bytes.subarray(0,15)));
    bytes[4]=2;
    assert.throws(()=>decodeCursor(bytes));
    assert.throws(()=>decodeCursor(new Uint8Array()));
});

test('all resources, drag, disabling and restoration preserve the last cursor on missing texture',()=>{
    let renders=0;
    const bank=new CursorBank(image=>`${++renders}:${image.hotspot}`);
    const bytes=new Uint8Array([1,0,1,0,0,0,0,0,1,2,3,255]);
    bank.load(Array.from({length:7},()=>bytes));
    for (let i=0;i<7;i++) assert.equal(bank.select(String(i)),`${i+1}:0,0`);
    assert.equal(bank.select('@icon',bytes),'8:0,0');
    assert.equal(bank.select('@missing'),'8:0,0');
    assert.equal(bank.select('system'),'default');
    assert.equal(bank.select('0'),'1:0,0');
    assert.equal(renders,8);
});

test('Ctrl+C and Cmd+C copy on every layout, and the shortcut of the developer tools does not',()=>{
    assert.equal(copyShortcut({code:'KeyC',key:'c',ctrlKey:true}),true);
    assert.equal(copyShortcut({code:'KeyC',key:'c',metaKey:true}),true);
    assert.equal(copyShortcut({code:'KeyC',key:'\u0441',ctrlKey:true}),true);
    assert.equal(copyShortcut({code:'KeyC',key:'C',ctrlKey:true,shiftKey:true}),false);
    assert.equal(copyShortcut({code:'KeyC',key:'c',ctrlKey:false,metaKey:false}),false);
    assert.equal(copyShortcut({code:'KeyV',key:'v',ctrlKey:true}),false);
});
