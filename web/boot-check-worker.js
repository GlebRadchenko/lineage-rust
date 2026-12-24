onmessage=async({data:canvas})=>{
 try {
  postMessage('Importing the current engine…');
  const {default:init,WebClient}=await import(`./pkg/killer_web.js?v=${Date.now()}`);
  postMessage('Loading WebAssembly…');
  await init({module_or_path:fetch('./pkg/killer_web_bg.wasm',{cache:'no-store'})});
  postMessage('Starting WebGPU…');
  const client=await WebClient.create(canvas,1);
  client.frame(0);
  const profile=JSON.parse(client.performance_stats());
  postMessage(`Passed: current engine started in the Worker, WebGPU created and a frame rendered. SIMD ${profile.simd?'on':'off'}; metrics available.`);
 } catch(error) {postMessage(String(error));}
};
