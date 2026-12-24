import {Preparation} from './preparation-cache.mjs';

onmessage=async({data})=>{
    const report=text=>postMessage({text});
    const preparation=new Preparation(data.files,String(Date.now()),report,stats=>report(`Preparation: ${JSON.stringify(stats)}`));
    try {
        const {default:init,WebClient,prepare_world}=await import(`./pkg/killer_web.js?v=${Date.now()}`);
        const wasm=await init({module_or_path:fetch('./pkg/killer_web_bg.wasm',{cache:'no-store'})});
        const memory=()=>`${(wasm.memory.buffer.byteLength/1048576).toFixed(1)} MiB of linear WASM memory`;
        if (data.inspect) {
            const stop=new Error('End of the scene inspection');
            const start=performance.now();
            let snapshot;
            try {
                prepare_world(data.files,data.settings,data.tile,()=>{},()=>{},phase=>{
                    const profile={phase,elapsedMs:performance.now()-start,wasmCapacityMiB:wasm.memory.buffer.byteLength/1048576};
                    report(`Inspection: ${JSON.stringify(profile)}`);
                    if (phase==='encode') {snapshot=profile;throw stop;}
                });
            } catch(error) {if(error!==stop) throw error;}
            if (!snapshot) throw Error('The inspection did not stop before the cache was written');
            postMessage({done:true,text:`INSPECTION DONE: scene built and released before cache, collision and GPU. ${JSON.stringify(snapshot)}. Does not check entering the game.`});
            return;
        }
        const results=[];
        for (let attempt=1;attempt<=2;attempt++) {
            report(`${data.tile}: load ${attempt}/2 with isolated preparation…`);
            const start=performance.now();
            const prepared=await preparation.run(data.tile,data.settings);
            report(`${prepared.hit?'Valid cache':'Cache created'} in ${(prepared.prepareMs/1000).toFixed(1)} s. Installing scene/collision…`);
            const client=await WebClient.create(data.canvas,1);
            try {
                client.restore_preferences(data.preferences);
                client.restore_settings(data.settings);
                client.mount_files(data.files);
                if(data.tile==='lobby') client.load_prepared_lobby(prepared.scene);
                else client.load_prepared_tile(data.tile,prepared.scene,prepared.trace);
                const stages=JSON.parse(client.loading_stats());
                const elapsed=(performance.now()-start)/1000;
                report(`Load ${attempt}: ${elapsed.toFixed(1)} s; ${memory()}; stages: ${JSON.stringify(stages)}`);
                results.push({hit:prepared.hit,totalSeconds:elapsed,prepareMs:prepared.prepareMs,stages});
            } finally {client.free();}
        }
        if (!results[1].hit) throw Error('The second load did not reuse the cache');
        postMessage({done:true,text:`PASSED: two complete loads of ${data.tile}; the second with a valid cache. ${JSON.stringify(results)}. Going online was not exercised.`});
    } catch(error) {postMessage({done:true,text:String(error?.stack||error)});}
    finally {preparation.cancel();}
};
