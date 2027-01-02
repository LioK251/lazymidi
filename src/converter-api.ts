import {invoke,convertFileSrc} from "@tauri-apps/api/core";
import "../public/converter/file-names.js";
export const displayName=(name:string)=>window.ConverterNames.display(name);
export type Values=Record<string,unknown>;
export type Point={chord:number;value:number};
export type ChordSpan={chord:number;start:number;end:number};
export type PianoOptions={track_ids?:string[];split?:number;rhythm?:"readable"|"clean"|"normal"|"fine"};
export type PianoContent={hands?:{hash:string;revision:number};midi_filename:string;musicxml:string;midi_base64:string;tracks:{id:string;name:string;piano:boolean}[];track_ids:string[];split:number;rhythm:"readable"|"clean"|"normal"|"fine";qwerty_settings:Values;estimated_tempo?:number;timing?:{beat:number;time:number}[]};
export type SheetContent={mode?:"qwerty"|"piano";piano?:PianoContent;text?:string;original_text?:string|null;image?:string;sheets_filename?:string;revision?:number;line_chord_spans?:ChordSpan[][];source?:{midi_filename:string;manual_token?:string;settings:Values;line_chord_map:number[]}};
export type ManualTransposes={token:string;settings:Values};
export function generalSettings(settings:Values):Values{
  const {manual_transpose_points,regular_grouping,...general}=settings;
  return regular_grouping?{...general,...grouping(regular_grouping as Values)}:general;
}
export function grouping(settings:Values){
  return {quantize:settings.quantize??defaults.quantize,sequential_quantizes:settings.sequential_quantizes??defaults.sequential_quantizes};
}
export function withManualGrouping(settings:Values):Values{
  return {...settings,regular_grouping:settings.regular_grouping??grouping(settings)};
}
export const transposeModes={auto:"Auto",multi:"Multi",manual:"Manual",none:"Original"};
export const defaults:Values={compute_device:"cpu",always_open_float:false,resilience:2,place_shifted_notes:"start",place_out_of_range_notes:"inorder",break_lines_how:"manually",break_lines_every:4,quantize:35,classic_chord_order:true,sequential_quantizes:false,curly_braces_for_quantized_chords:false,include_out_of_range:true,show_tempo_timing_marks:true,show_out_of_range_text_marks:true,out_of_range_separator:":",show_bpm_changes_as_comments:true,transpose_mode:"auto",manual_transpose_points:[],visualizer_style:"lumen",visualizer_video_format:"mp4",visualizer_speed:200,visualizer_labels:true,visualizer_particles:true,visualizer_performance_mode:false,visualizer_scenes:{},hand_color_mode:"hands",hand_left_color:"#38bdf8",hand_right_color:"#f472b6",download_hands:true};
export const converterRequest=<T,>(path:string,body?:unknown):Promise<T>=>invoke("converter_request",{method:body===undefined?"GET":"POST",path,body:body??null});
export const converterAsset=(scope:string,name:string)=>convertFileSrc(`${scope}/${name}`,"converter");
export const visualizerSetting=(key:string)=>key!=="visualizer_hands"&&(key.startsWith("visualizer_")||key.startsWith("hand_")||key==="download_hands");
export function pitchPoints(points:Point[]):Point[]{return points.map(point=>({...point,value:0-point.value}));}
export function gamePoints(settings:Values):Point[]{return pitchPoints((settings.manual_transpose_points??[]) as Point[]);}
export function transposeRange(points:Point[],first:number,last:number,value:number,finalChord:number):Point[]{
  const changes=new Map(points.map(point=>[point.chord,point.value]));
  const restore=[...changes.keys()].filter(chord=>chord<=last+1).reduce((latest,chord)=>Math.max(latest,chord),-1);
  const restoreValue=changes.get(restore)??0;
  for(const chord of changes.keys())if(first<=chord&&chord<=last)changes.delete(chord);
  changes.set(first,value);
  if(last<finalChord&&value!==restoreValue&&!changes.has(last+1))changes.set(last+1,restoreValue);
  return [...changes].sort(([a],[b])=>a-b).map(([chord,value])=>({chord,value}));
}
