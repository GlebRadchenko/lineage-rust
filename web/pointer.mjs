// The place of the key, as on the desktop: a layout without Latin letters has another letter there.
export const copyShortcut=event=>event.code==='KeyC' && (event.ctrlKey || event.metaKey) && !event.altKey && !event.shiftKey;

export class PointerDelta {
    last=null;
    update(kind,x,y) {
        const previous=this.last;
        this.last=kind==='leave' || kind==='cancel' ? null : [x,y];
        return kind==='move' && previous ? [x-previous[0],y-previous[1]] : [0,0];
    }
}

const SLOP=10,LONG_PRESS_MS=500,PINCH_PIXELS_PER_NOTCH=48;

// A touchscreen speaks the mouse the game knows, as the native client does: a tap clicks, a finger that moves
// drags a window with the left button and turns the camera beside the windows, so its moves hold the right button.
// A long press right-clicks, two fingers drag the camera with the right button and their spread zooms like the wheel.
export class TouchGestures {
    fingers=new Map();
    state='idle';
    origin=null;
    last=null;
    spread=null;
    timer=0;
    constructor(pointer,wheel) {this.pointer=pointer;this.wheel=wheel;}
    center() {
        let x=0,y=0;
        for (const [fx,fy] of this.fingers.values()) {x+=fx;y+=fy;}
        return [x/this.fingers.size,y/this.fingers.size];
    }
    distance() {
        const [a,b]=[...this.fingers.values()];
        return b ? Math.hypot(a[0]-b[0],a[1]-b[1]) : null;
    }
    move(x,y,buttons) {
        const [dx,dy]=this.last ? [x-this.last[0],y-this.last[1]] : [0,0];
        this.last=[x,y];
        this.pointer('move',x,y,dx,dy,buttons,-1);
    }
    handle(kind,id,x,y) {
        if (kind==='down') {
            this.fingers.set(id,[x,y]);
            if (this.fingers.size===1) {
                this.state='pending';this.origin=[x,y];this.last=null;
                this.move(x,y,0);
                this.timer=setTimeout(()=>{
                    if (this.state!=='pending') return;
                    this.state='spent';
                    this.pointer('down',...this.origin,0,0,2,2);
                    this.pointer('up',...this.origin,0,0,0,2);
                },LONG_PRESS_MS);
            } else if (this.fingers.size===2) {
                clearTimeout(this.timer);
                if (this.state==='dragging') this.pointer('up',...this.last,0,0,0,0);
                this.state='camera';
                const [cx,cy]=this.center();
                this.last=null;this.move(cx,cy,0);
                this.pointer('down',cx,cy,0,0,2,2);
                this.spread=this.distance();
            }
            return;
        }
        if (!this.fingers.has(id)) return;
        if (kind==='move') {
            this.fingers.set(id,[x,y]);
            if (this.state==='camera') {
                const [cx,cy]=this.center();
                this.move(cx,cy,2);
                const spread=this.distance();
                if (spread!==null && this.spread!==null) {
                    const notches=(spread-this.spread)/PINCH_PIXELS_PER_NOTCH;
                    if (Math.abs(notches)>=0.05) {this.wheel(cx,cy,notches);this.spread=spread;}
                }
            } else if (this.fingers.size===1) {
                if (this.state==='pending' && Math.hypot(x-this.origin[0],y-this.origin[1])>SLOP) {
                    clearTimeout(this.timer);
                    this.state='dragging';
                    this.last=null;this.move(...this.origin,0);
                    this.pointer('down',...this.origin,0,0,2,0);
                }
                if (this.state==='dragging') this.move(x,y,2);
            }
            return;
        }
        this.fingers.delete(id);
        if (this.state==='camera') {
            if (this.fingers.size<2) {
                const [ux,uy]=this.last || [x,y];
                this.pointer('up',ux,uy,0,0,0,2);
                this.state=this.fingers.size ? 'spent' : 'idle';
                this.spread=null;
            }
        } else if (this.state==='pending' && kind==='up') {
            clearTimeout(this.timer);
            this.pointer('down',...this.origin,0,0,1,0);
            this.pointer('up',...this.origin,0,0,0,0);
            this.state='idle';
        } else if (this.state==='dragging') {
            this.move(x,y,2);
            this.pointer(kind==='up' ? 'up' : 'cancel',x,y,0,0,0,0);
            this.state='idle';
        } else {clearTimeout(this.timer);this.state='idle';}
        if (!this.fingers.size) {this.state='idle';this.last=null;}
    }
}

export function decodeCursor(bytes) {
    const view=new DataView(bytes.buffer,bytes.byteOffset,bytes.byteLength);
    const width=view.getUint16(0,true),height=view.getUint16(2,true);
    const hotspot=[view.getUint16(4,true),view.getUint16(6,true)];
    if (!width || !height || bytes.length!==8+width*height*4 || hotspot[0]>=width || hotspot[1]>=height) throw new Error('Invalid cursor');
    return {width,height,hotspot,rgba:new Uint8ClampedArray(bytes.slice(8))};
}

export class CursorBank {
    resources=[];
    current='default';
    constructor(render) { this.render=render; }
    load(resources) {
        this.resources=resources.map(bytes=>this.render(decodeCursor(bytes)));
        this.current=this.resources[0] || 'default';
        return this.current;
    }
    select(key,bytes) {
        if (key==='system') this.current='default';
        else if (key.startsWith('@')) {
            if (bytes) this.current=this.render(decodeCursor(bytes));
        } else if (this.resources[Number(key)]) this.current=this.resources[Number(key)];
        return this.current;
    }
}
