import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";

import { MarkdownAnswer } from "./MarkdownAnswer";

describe("MarkdownAnswer", () => {
  it("renders citation markers as clickable source links", () => {
    const onCitationClick = vi.fn();
    render(
      <MarkdownAnswer onCitationClick={onCitationClick}>
        {"The document says hello [S1]."}
      </MarkdownAnswer>,
    );

    fireEvent.click(screen.getByRole("link", { name: "[S1]" }));

    expect(onCitationClick).toHaveBeenCalledWith("S1");
  });

  it("does not render raw document HTML", () => {
    const { container } = render(
      <MarkdownAnswer onCitationClick={() => undefined}>
        {'Before <img src="x" onerror="alert(1)" /> after.'}
      </MarkdownAnswer>,
    );

    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("[onerror]")).toBeNull();
  });

  it("highlights code without interpreting its contents as HTML", () => {
    const { container } = render(
      <MarkdownAnswer onCitationClick={() => undefined}>
        {"```javascript\nconst value = '<img src=x onerror=alert(1)>';\n```"}
      </MarkdownAnswer>,
    );
    expect(container.querySelector(".hljs-keyword")).not.toBeNull();
    expect(container.querySelector("img")).toBeNull();
    expect(container.querySelector("code")?.textContent).toContain("<img");
  });
});

it("copies only code text and labels the action in Turkish",async()=>{
  const writeText=vi.fn().mockResolvedValue(undefined);
  Object.defineProperty(navigator,"clipboard",{configurable:true,value:{writeText}});
  try{
    render(<MarkdownAnswer locale="tr" onCitationClick={vi.fn()}>{"```py\nprint('Türkçe')\n```"}</MarkdownAnswer>);
    fireEvent.click(screen.getByText("Kodu kopyala"));
    await screen.findByText("Kopyalandı");
    expect(writeText).toHaveBeenCalledWith("print('Türkçe')\n");
  }finally{Reflect.deleteProperty(navigator,"clipboard");}
});
