import { invoke } from '@tauri-apps/api/core'
import { open } from '@tauri-apps/plugin-dialog'
import { isBusyProcess } from './render'

const toggle = [['0','Off'],['1','On']]
const pct = Array.from({length:21}, (_,i)=>[String(i/20),i*5+'%'])
const fields: [string,string,string[][]][] = [
  ['NeuralUplift','Neural rendering',toggle],
  ['NRPasses','Rendering passes',['1','2','3','4'].map(v=>[v,v+'×'])],
  ['NRChainedHistory','Chained history',toggle],
  ['NRFollowInputRes','Follow input resolution',toggle],
  ['NRResolutionScale','Resolution scale',[['0.25','25%'],['0.5','50%'],['0.75','75%'],['1','100%']]],
  ['NRIntensity','Intensity',pct],['NRLookStrength','Look strength',pct],
  ['NRColorStrength','Colour strength',pct],['NRLocalStructure','Local detail',pct],
  ['NRLocalTone','Local tone',pct],['NRSkinStructure','Skin detail',[['-1','Auto'],...pct]],
  ['NRAutoMask','Automatic mask',toggle],
  ['NRStyle','Style',['0','1','2'].map(v=>[v,'Style '+v])],
  ['NRPreset','Model preset',['0','1','2'].map(v=>[v,'Preset '+v])],
]

export function mountReno(host:HTMLElement){
  const panel=host.querySelector<HTMLElement>('[data-reno]')
  if(!panel)return
  const note=document.createElement('p')
  note.className='setting-desc'
  note.setAttribute('role','status')
  const controls=document.createElement('div')
  panel.replaceChildren(note,controls)
  async function refresh(edit?:[string,string],source?:string){
    if(!panel)return
    const disabled=isBusyProcess()
    controls.inert=true
    note.textContent=source?'Checking local files…':'Reading ReShade.ini…'
    try{
      const data=await invoke<Record<string,string>>('reno_settings',{edit:edit??null,source:source??null})
      if(!panel.isConnected)return
      controls.replaceChildren()
      const ready=data.ready==='1'
      note.textContent = ready
        ? (disabled ? 'Use Home in game. Close the game to edit here.' : 'Home opens RenoDX in game. Changes apply on next launch.')
        : 'Choose the folder containing ReShade and RenoDX.'
      if (source && ready) note.textContent = 'Installation verified. ' + note.textContent
      if (ready && data.shared === '1') note.textContent += ' MFG handles frame generation.'
      if (!disabled) {
        const warning = document.createElement('p')
        warning.className = 'setting-desc'
        warning.textContent = 'With MFG, other RenoDX games on this account can load the shared unsigned DLL.'
        const button=document.createElement('button')
        button.className='btn sm reno-install'
        button.textContent=ready?'Verify or repair from folder':'Install ReShade from folder'
        button.disabled=disabled
        button.onclick=async()=>{
          const path=await open({directory:true,multiple:false})
          if(path)void refresh(undefined,path)
        }
        controls.append(warning,button)
      }
      if(!ready)return
      for(const [key,title,choices] of fields){
        if(!(key in data))continue
        const label=document.createElement('label')
        label.className='reno-field'
        label.textContent=title
        const select=document.createElement('select')
        const current=choices.find(([v])=>Number(v)===Number(data[key]))?.[0]??data[key]
        for(const [v,text] of choices)select.add(new Option(text,v))
        if(!choices.some(([v])=>v===current))select.add(new Option(current,current))
        select.value=current
        select.disabled=disabled||(key==='NRResolutionScale'&&data.NRFollowInputRes==='1')
        select.onchange=()=>{const value=select.value;select.value=current;void refresh([key,value])}
        label.append(select);controls.append(label)
      }
    }catch(error){note.textContent=String(error)}
    finally{controls.inert=false}
  }
  void refresh()
}
