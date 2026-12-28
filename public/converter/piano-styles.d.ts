export {};
declare global {
  interface Window {
    PianoStyles: {
      styles: Record<string, {name:string;description:string}>;
      keyboardStyles: Record<string,string>;
      noteStyles: Record<string,string>;
      sheetStyles: Record<string,string>;
      normalize(value:unknown):string;
      normalizeBackground(value:unknown):string;
      normalizeKeyboard(value:unknown):string;
      normalizeNoteStyle(value:unknown):string;
      normalizeSheetStyle(value:unknown):string;
      preview(canvas:HTMLCanvasElement,id:string,settings?:Record<string,unknown>):void;
    };
  }
}
