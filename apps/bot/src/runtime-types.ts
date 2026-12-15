export type DiscordBotRuntime = {
  modelId: string;
  isReady(): boolean;
  stop(): Promise<void>;
};
