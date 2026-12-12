// Standalone design-preview data. These are not live engine measurements.
export const channels = {
 dyno:{name:'Dyno sweep',unit:'N·m / kW',domain:'rpm',color:'#98672e',value:186.4,max:250},
 rpm:{name:'Engine speed',unit:'RPM',domain:'time',color:'#3d627a',value:4280,max:8000},
 intake:{name:'Intake manifold pressure',unit:'kPa abs',domain:'time',color:'#567063',value:68.2,max:110},
 exhaust:{name:'Exhaust pressure',unit:'kPa abs',domain:'time',color:'#98672e',value:104.8,max:150},
 throttle:{name:'Throttle opening',unit:'%',domain:'time',color:'#86733b',value:32,max:100},
 clutch:{name:'Clutch engagement',unit:'%',domain:'time',color:'#6d787e',value:100,max:100},
 torque:{name:'Dyno torque',unit:'N·m',domain:'time',color:'#98672e',value:186.4,max:250},
 power:{name:'Dyno power',unit:'kW',domain:'time',color:'#3d627a',value:83.5,max:130},
 audio:{name:'Audio queue',unit:'ms',domain:'time',color:'#885a4e',value:23.2,max:60},
};
export const configurations={flat4:{name:'Flat-four · schematic sample',banks:2,cylindersPerBank:2,angle:180},inline4:{name:'Inline-four · schematic sample',banks:1,cylindersPerBank:4,angle:0},v8:{name:'V8 · schematic sample',banks:2,cylindersPerBank:4,angle:90}};
export function initialState(){return {main:'dyno',slots:['rpm','intake','exhaust','throttle','clutch','torque','power','audio'],overlays:[],views:{},heights:{}};}
export function promote(state,index){if(!Number.isInteger(index)||index<0||index>=state.slots.length)throw Error('Invalid slot');const next={...state,slots:[...state.slots]};[next.main,next.slots[index]]=[state.slots[index],state.main];next.overlays=state.overlays.filter(id=>id!==next.main&&channels[id].domain===channels[next.main].domain).slice(0,2);return next;}
export function reorder(state,from,to){if(![from,to].every(i=>Number.isInteger(i)&&i>=0&&i<state.slots.length))throw Error('Invalid reorder');const slots=[...state.slots];const [id]=slots.splice(from,1);slots.splice(to,0,id);return {...state,slots};}
export function overlay(state,id){if(!state.slots.includes(id)||channels[id].domain!==channels[state.main].domain)throw Error('Choose channels with the same horizontal axis');if(state.overlays.includes(id))return {...state,overlays:state.overlays.filter(x=>x!==id)};if(state.overlays.length>=2)throw Error('Use up to two overlays; each retains its labeled scale');return {...state,overlays:[...state.overlays,id]};}
export function sample(id,t){const c=channels[id];if(id==='dyno')return 45+175*Math.sin(t*Math.PI*.82);if(id==='rpm')return 950+3350/(1+Math.exp(-(t-.3)*16))+45*Math.sin(t*34);if(id==='throttle')return t<.15?4:t<.4?4+(t-.15)*112:32;return Math.max(0,Math.min(c.max,c.value*(1+.025*Math.sin(t*48)+.008*Math.cos(t*107))));}

export const keyGroups = [
 {name:'ENGINE', rows:[['A','Ignition on / off'],['S','Starter · hold'],['Q W E R','Throttle · 1 / 10 / 20 / 100%']]},
 {name:'TRANSMISSION', rows:[['↑ ↓','Shift up / down'],['Shift','Clutch fully depressed'],['T / U','Clutch in / out'],['Y','Hold clutch position']]},
 {name:'DYNO & FINE CONTROL', rows:[['D','Dyno on / off'],['H','Dyno hold'],['Space','Fine throttle + slow clutch']]},
 {name:'SIMULATION', rows:[['1 2 3','Speed · 1/10, 1/100, 1/200'],['4 5','Speed · 1/500, 1/1000'],['Release','Speed keys → real time'],['Esc','Close window']]}
];
