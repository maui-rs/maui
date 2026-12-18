/** Host-provided subset of the WeChat Mini Program API. */
export interface ChatPicker {
  chooseMessageFile?: (options: {
    count: 1;
    type: "file";
    success(result: { tempFiles: Array<{ name: string }> }): void;
    fail(error: { errMsg: string }): void;
  }) => void;
}

export interface PageData {
  fileName: string;
  canPick: boolean;
}

/** Create one adapter per page. Call onUnload before discarding the page. */
export function createFilePage(
  host: ChatPicker,
  setData: (patch: Partial<PageData>) => void,
  onError: (message: string) => void,
) {
  let active = true;
  let current = 0;
  let fileName = "";
  const data: PageData = {
    fileName,
    canPick: typeof host.chooseMessageFile === "function",
  };
  return {
    data,
    choose() {
      if (!active || !host.chooseMessageFile) return;
      const request = ++current;
      host.chooseMessageFile({
        count: 1,
        type: "file",
        success({ tempFiles }) {
          if (!active || current !== request) return;
          const name = tempFiles[0]?.name;
          if (!name || name === fileName) return;
          fileName = name;
          setData({ fileName });
        },
        fail({ errMsg }) {
          if (active && current === request && !/:fail cancel$/i.test(errMsg)) {
            onError(errMsg);
          }
        },
      });
    },
    onUnload() {
      active = false;
    },
  };
}
