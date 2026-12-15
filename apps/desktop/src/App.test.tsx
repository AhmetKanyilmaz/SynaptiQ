import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { expect, it, vi, afterEach } from "vitest";
import App, { OutputLimitNotice } from "./App";
import { bridge } from "./lib/bridge";

afterEach(cleanup);

it("warns when native generation reaches its output limit", () => {
  const view = render(<OutputLimitNotice stopReason="token_limit" locale="tr" />);
  expect(screen.getByRole("status")).toHaveTextContent("eksik kalmış olabilir");
  view.rerender(<OutputLimitNotice stopReason="end_of_generation" locale="tr" />);
  expect(screen.queryByRole("status")).not.toBeInTheDocument();
  view.rerender(<OutputLimitNotice stopReason="token_limit" locale="en" />);
  expect(screen.getByRole("status")).toHaveTextContent("may be incomplete");
});

vi.mock("./lib/bridge", () => ({
  isBrowserPreview: false,
  bridge: {
    getSettings: vi.fn(async () => ({
      locale: "en", setupCompleted: true, provider: "native", model: "local",
      nativeModelPath: "model.gguf", offlineMode: true, endpoint: "",
    })),
    getSystemOverview: async () => null,
    getHardwareRecommendations: async () => null,
    listDocuments: async () => [],
    listEmbeddingModels: async () => [],
    listWorkspaces: async () => [{ id: "default", name: "Library" }],
    listConversations: async () => [{ id: "chat", title: "Test" }],
    createConversation: async () => ({ id: "chat", title: "Test" }),
    selectFiles: async () => ["Atlas.pdf"],
    indexDocuments: async () => [
      { filename: "Atlas.pdf", documentId: "atlas", status: "alreadyIndexed" },
    ],
    getConversationMessages: vi.fn(),
    startChat: vi.fn(),
  },
}));

it("carries an already indexed attachment through send and displays its cited page", async () => {
  vi.mocked(bridge.startChat).mockImplementation(async ({ generationId }, notify) => {
    notify({
      generationId, kind: "completed",
      answer: {
        answer: "ALDER-8642 [S1]", insufficientEvidence: false,
        citations: [{ documentId: "atlas", filename: "Atlas.pdf", pageNumber: 1,
          sourceId: "S1", chunkId: "chunk", excerpt: "Code ALDER-8642", sourceAvailable: true }],
      },
    });
    return {mode:"automatic",scope:[{filename:"Atlas.pdf",documentId:"atlas"}],documents:true};
  });
  render(<App />);
  await screen.findByText("Library");
  fireEvent.click(await screen.findByLabelText("Attach documents"));
  await screen.findByLabelText("Remove attachment Atlas.pdf");
  fireEvent.change(screen.getByPlaceholderText(/Write a message/), { target: { value: "What code?" } });
  fireEvent.click(screen.getByLabelText("Send"));
  await waitFor(() => expect(bridge.startChat).toHaveBeenCalledWith(
    expect.objectContaining({ workspaceId: "default", conversationId: "chat", documentIds: ["atlas"] }),
    expect.any(Function),
  ));
  expect(within(screen.getByRole("article")).getByText("Atlas.pdf")).toBeInTheDocument();
  const panel = within(screen.getByRole("complementary", { name: "Sources" }));
  expect(panel.getByText("Code ALDER-8642")).toBeInTheDocument();
  expect(panel.getByText(/page 1/i)).toBeInTheDocument();
});

it("supports general and document overrides without adding files",async()=>{
  const send=vi.mocked(bridge.startChat);
  send.mockImplementation(async({generationId,mode},notify)=>{
    notify({generationId,kind:"completed",answer:{answer:"Merhaba",citations:[],insufficientEvidence:false}});
    return {mode:mode??"automatic",documents:false,scope:[]};
  });
  render(<App/>);
  const selector=await screen.findByLabelText("Chat mode");
  expect(screen.queryByRole("complementary", {name:"Sources"})).not.toBeInTheDocument();
  fireEvent.click(screen.getByLabelText("Show sources"));
  expect(screen.getByRole("complementary", {name:"Sources"})).toBeVisible();
  fireEvent.click(screen.getByRole("button", {name:"Sources"}));
  expect(within(selector).getByRole("option", {name:"Full document"})).toHaveValue("fullContext");
  fireEvent.change(selector,{target:{value:"document"}});
  expect(screen.getByPlaceholderText(/Ask a question/)).toBeVisible();
  fireEvent.change(selector,{target:{value:"general"}});
  fireEvent.change(screen.getByPlaceholderText("Write a message..."),{target:{value:"Naber?"}});
  fireEvent.click(screen.getByLabelText("Send"));
  await waitFor(()=>expect(send).toHaveBeenCalledWith(expect.objectContaining({mode:"general",documentIds:[],scopeIds:[]}),expect.any(Function)));
  expect(await screen.findByText("Merhaba")).toBeVisible();
});

it("restores scope, file size and the original response source after reopening",async()=>{
  const file={documentId:"atlas",filename:"Atlas.pdf",fileSize:2048};
  const base={conversationId:"chat",createdAt:"today",status:"complete" as const,
    insufficientEvidence:false,error:null,citations:[]};
  vi.mocked(bridge.getConversationMessages).mockResolvedValueOnce([
    {...base,id:"u1",position:0,role:"user",content:"Summary",attachments:[file],
      chat:{mode:"document",documents:true,scope:[file]}},
    {...base,id:"a1",position:1,role:"assistant",content:"First answer [S1]",citations:[
      {...file,sourceId:"S1",chunkId:"c",excerpt:"First excerpt",pageNumber:1,sourceAvailable:true}]},
    {...base,id:"u2",position:2,role:"user",content:"More",
      chat:{mode:"document",documents:true,scope:[file]}},
    {...base,id:"a2",position:3,role:"assistant",content:"Second answer [S1]",citations:[
      {...file,sourceId:"S1",chunkId:"d",excerpt:"Second excerpt",pageNumber:2,sourceAvailable:true}]}
  ]);
  render(<App/>);
  fireEvent.click(await screen.findByTitle("Test"));
  expect(await screen.findByText(/2.0 KiB/)).toBeVisible();
  expect(screen.getByLabelText("Chat mode")).toHaveValue("document");
  expect(screen.getByText("Second excerpt")).toBeVisible();
  fireEvent.click(screen.getAllByRole("link",{name:"[S1]"})[0]);
  expect(screen.getByText("First excerpt")).toBeVisible();
  fireEvent.click(screen.getByLabelText("Remove attachment Atlas.pdf"));
  expect(screen.getByText(/2.0 KiB/)).toBeVisible();
  expect(screen.queryByLabelText("Remove attachment Atlas.pdf")).not.toBeInTheDocument();
});

it.each([
  ["tr", "qwen3-0-6b.gguf", "Belge analizi"],
  ["en", "C:\\models\\Qwen3-0.6B-Q4_K_M.gguf", "document analysis"],
] as const)("warns about small Qwen3 limitations in %s", async (locale, nativeModelPath, text) => {
  vi.mocked(bridge.getSettings).mockResolvedValueOnce({
    ...await bridge.getSettings(), locale, nativeModelPath,
  });
  render(<App />);
  expect(await screen.findByText(new RegExp(text))).toHaveTextContent("Qwen3 4B");
});
