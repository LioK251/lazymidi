import {afterEach, expect, it, vi} from "vitest";
import {cleanup, fireEvent, render, screen} from "@testing-library/react";
import {invoke} from "@tauri-apps/api/core";
import DisplayArea from "./DisplayArea";

vi.mock("@tauri-apps/api/core",()=>({invoke:vi.fn(),isTauri:()=>false}));
afterEach(()=>{cleanup();vi.resetAllMocks();});

const preview={image:"data:image/png;base64,AA==",width:1000,height:500,found:[[.2,.3,.15,.16],-4]};
function openPicker(){
  const change=vi.fn();
  const {container}=render(<DisplayArea area={null} change={change}/>);
  const dialog=container.querySelector("dialog")!;
  dialog.showModal=()=>{dialog.open=true;};
  dialog.close=()=>{dialog.open=false;fireEvent(dialog,new Event("close"));};
  fireEvent.click(screen.getByText("Select Display Area",{selector:"button"}));
  return change;
}

it("suggests the read display and saves one-pixel adjustments only on confirmation",async()=>{
  vi.mocked(invoke).mockResolvedValue(preview);
  const change=openPicker();
  expect(await screen.findByText("-4")).toBeTruthy();
  const image=screen.getByRole("group",{name:"Display selection"});
  fireEvent.keyDown(image,{key:"ArrowLeft"});
  fireEvent.keyDown(image,{key:"ArrowDown",shiftKey:true});
  expect(change).not.toHaveBeenCalled();
  fireEvent.click(screen.getByText("Use Area"));
  expect(change).toHaveBeenCalledWith([.199,.3,.15,.162]);
  expect(invoke).toHaveBeenCalledExactlyOnceWith("transpose_preview");
});

it("refreshes after a capture failure and cancels without saving",async()=>{
  vi.mocked(invoke).mockRejectedValueOnce("Roblox is not open.").mockResolvedValueOnce({...preview,found:null});
  const change=openPicker();
  await screen.findByRole("dialog");
  expect(screen.queryByRole("alert")).toBeNull();
  expect(screen.getByText<HTMLButtonElement>("Use Area").disabled).toBe(true);
  fireEvent.click(screen.getByText("Refresh Preview"));
  await screen.findByText("Draw a box to select the display");
  expect(screen.getByText<HTMLButtonElement>("Use Area").disabled).toBe(true);
  fireEvent.click(screen.getByText("Cancel"));
  expect(change).not.toHaveBeenCalled();
});
