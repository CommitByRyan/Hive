import { useCallback, useEffect, useMemo, useRef, useState, useSyncExternalStore } from "react";
import {
  HiveApiClient,
  InMemoryStore,
  MissionSession,
  describeActionError,
  type ApprovalSummary,
  type ModelCapability,
  type StoreError,
} from "../data";
import type { PlanControl } from "../views/plan";
import type { ThreadActions } from "../views/thread/ThreadView";
import type {
  SettingsActions,
  SettingsSaveRequest,
  SettingsSnapshot,
  SettingsStatus,
} from "../views/settings/types";
import {
  describeInvokeError,
  sidecarSession,
  sidecarStart,
  createSidecarStartCoordinator,
  sidecarStatus,
  type SidecarState,
} from "./sidecar";

export interface LocalSettings {
  defaultModel: string;
  defaultEffort: string;
}

export type BootState = "idle" | "starting" | "ready" | "error";

const LOCAL_SETTINGS_KEY = "hive.desktop.settings.v1";
const startSidecar = createSidecarStartCoordinator();

function readLocalSettings(): LocalSettings {
  try {
    const raw = localStorage.getItem(LOCAL_SETTINGS_KEY);
    if (!raw) {
      return { defaultModel: "", defaultEffort: "" };
    }
    const parsed = JSON.parse(raw) as Partial<LocalSettings>;
    return {
      defaultModel: typeof parsed.defaultModel === "string" ? parsed.defaultModel : "",
      defaultEffort: typeof parsed.defaultEffort === "string" ? parsed.defaultEffort : "",
    };
  } catch {
    return { defaultModel: "", defaultEffort: "" };
  }
}

function writeLocalSettings(settings: LocalSettings): void {
  localStorage.setItem(LOCAL_SETTINGS_KEY, JSON.stringify(settings));
}

export function useDesktop() {
  const storeRef = useRef<InMemoryStore | null>(null);
  if (!storeRef.current) {
    storeRef.current = new InMemoryStore();
  }
  const store = storeRef.current;
  const sessionRef = useRef<MissionSession | null>(null);
  const clientRef = useRef<HiveApiClient | null>(null);
  const bootingRef = useRef(false);

  const snapshot = useSyncExternalStore(store.subscribe, store.getSnapshot);

  const [bootState, setBootState] = useState<BootState>("idle");
  const [bootError, setBootError] = useState<string | null>(null);
  const [sidecar, setSidecar] = useState<SidecarState | null>(null);
  const [client, setClient] = useState<HiveApiClient | null>(null);
  const [models, setModels] = useState<ModelCapability[]>([]);
  const [modelsStatus, setModelsStatus] = useState<SettingsStatus>("loading");
  const [modelsError, setModelsError] = useState<string | null>(null);
  const [missionsError, setMissionsError] = useState<string | null>(null);
  const [loadingOlder, setLoadingOlder] = useState(false);
  const [threadActionError, setThreadActionError] = useState<string | null>(null);
  const [creatingMission, setCreatingMission] = useState(false);
  const [postingMessage, setPostingMessage] = useState(false);
  const [localSettings, setLocalSettings] = useState<LocalSettings>(() => readLocalSettings());
  const [settingsSnapshot, setSettingsSnapshot] = useState<SettingsSnapshot | undefined>(undefined);
  const [savingSettings, setSavingSettings] = useState(false);
  const [resettingSettings, setResettingSettings] = useState(false);

  const boot = useCallback(async () => {
    if (bootingRef.current) {
      return;
    }
    bootingRef.current = true;
    setBootState("starting");
    setBootError(null);
    try {
      let state = await sidecarStatus();
      if (state.status !== "running") {
        state = await startSidecar(() => sidecarStart());
      }
      if (state.status !== "running") {
        throw new Error(state.last_error ?? "sidecar 未能进入 running 状态");
      }
      const session = await sidecarSession();
      const nextClient = new HiveApiClient({
        baseUrl: session.base_url,
        token: session.token,
      });
      clientRef.current = nextClient;
      setClient(nextClient);
      setSidecar(state);
      setBootState("ready");
    } catch (error) {
      setBootState("error");
      setBootError(describeInvokeError(error));
    } finally {
      bootingRef.current = false;
    }
  }, []);

  useEffect(() => {
    void boot();
  }, [boot]);

  useEffect(
    () => () => {
      sessionRef.current?.close();
      sessionRef.current = null;
    },
    [],
  );

  const refreshMissions = useCallback(
    async (source?: HiveApiClient | null) => {
      const api = source ?? clientRef.current;
      if (!api) {
        return;
      }
      try {
        const result = await api.listMissions({ limit: 100 });
        store.setMissions(result.missions);
        setMissionsError(null);
      } catch (error) {
        setMissionsError(describeActionError(error));
      }
    },
    [store],
  );

  useEffect(() => {
    if (!client) {
      return;
    }
    let cancelled = false;
    setModelsStatus("loading");
    setModelsError(null);
    void (async () => {
      try {
        const response = await client.models();
        if (cancelled) {
          return;
        }
        setModels(response.models);
        setModelsStatus(response.models.length ? "ready" : "empty");
      } catch (error) {
        if (cancelled) {
          return;
        }
        setModelsError(describeActionError(error));
        setModelsStatus("error");
      }
    })();
    void refreshMissions(client);
    return () => {
      cancelled = true;
    };
  }, [client, refreshMissions]);

  const selectMission = useCallback(
    async (missionId: string) => {
      const api = clientRef.current;
      if (!api) {
        return;
      }
      setThreadActionError(null);
      sessionRef.current?.close();
      const session = new MissionSession(api, store);
      sessionRef.current = session;
      await session.start(missionId);
    },
    [store],
  );

  const createMission = useCallback(
    async (goal: string, title?: string) => {
      const api = clientRef.current;
      if (!api) {
        return;
      }
      setCreatingMission(true);
      setMissionsError(null);
      try {
        const response = await api.createMission(title ? { goal, title } : { goal });
        store.upsertMission(response.mission);
        await refreshMissions(api);
        await selectMission(response.mission.id);
      } catch (error) {
        setMissionsError(describeActionError(error));
      } finally {
        setCreatingMission(false);
      }
    },
    [store, refreshMissions, selectMission],
  );

  const postMessage = useCallback(
    async (content: string) => {
      const api = clientRef.current;
      const missionId = store.getSnapshot().activeMissionId;
      if (!api || !missionId) {
        return;
      }
      setPostingMessage(true);
      setThreadActionError(null);
      try {
        await api.postMessage(missionId, content);
        await sessionRef.current?.refresh();
        await refreshMissions(api);
      } catch (error) {
        setThreadActionError(describeActionError(error));
      } finally {
        setPostingMessage(false);
      }
    },
    [store, refreshMissions],
  );

  const onPostMessage = useCallback(
    (content: string) => {
      void postMessage(content);
    },
    [postMessage],
  );

  const decideApproval = useCallback(
    async (approvalId: string, decision: "approve" | "reject") => {
      const api = clientRef.current;
      if (!api) {
        return;
      }
      await api.decideApproval(approvalId, decision);
      await sessionRef.current?.refresh();
      await refreshMissions(api);
    },
    [refreshMissions],
  );

  const approveThread = useCallback(
    (approval: ApprovalSummary) => {
      setThreadActionError(null);
      void decideApproval(approval.id, "approve").catch((error: unknown) => {
        setThreadActionError(describeActionError(error));
      });
    },
    [decideApproval],
  );

  const rejectThread = useCallback(
    (approval: ApprovalSummary) => {
      setThreadActionError(null);
      void decideApproval(approval.id, "reject").catch((error: unknown) => {
        setThreadActionError(describeActionError(error));
      });
    },
    [decideApproval],
  );

  const threadActions: ThreadActions = useMemo(
    () => ({
      loadMore: () => {
        setLoadingOlder(true);
        void sessionRef.current
          ?.loadMoreTranscript()
          .catch((error: unknown) => {
            setThreadActionError(describeActionError(error));
          })
          .finally(() => setLoadingOlder(false));
      },
      refresh: () => {
        void sessionRef.current?.refresh().catch((error: unknown) => {
          setThreadActionError(describeActionError(error));
        });
        void refreshMissions();
      },
      approve: approveThread,
      reject: rejectThread,
    }),
    [approveThread, rejectThread, refreshMissions],
  );

  const planControl: PlanControl = useMemo(
    () => ({
      pauseMission: async (missionId: string) => {
        await clientRef.current?.pauseMission(missionId);
        await sessionRef.current?.refresh();
        await refreshMissions();
      },
      resumeMission: async (missionId: string) => {
        await clientRef.current?.resumeMission(missionId);
        await sessionRef.current?.refresh();
        await refreshMissions();
      },
      cancelMission: async (missionId: string) => {
        await clientRef.current?.cancelMission(missionId);
        await sessionRef.current?.refresh();
        await refreshMissions();
      },
      retryNode: async (nodeId: string) => {
        await clientRef.current?.retryNode(nodeId);
        await sessionRef.current?.refresh();
      },
      abortNode: async (nodeId: string) => {
        await clientRef.current?.abortNode(nodeId);
        await sessionRef.current?.refresh();
      },
      approveApproval: async (approvalId: string) => {
        await clientRef.current?.decideApproval(approvalId, "approve");
        await sessionRef.current?.refresh();
      },
      rejectApproval: async (approvalId: string) => {
        await clientRef.current?.decideApproval(approvalId, "reject");
        await sessionRef.current?.refresh();
      },
    }),
    [refreshMissions],
  );

  const buildSettingsSnapshot = useCallback((): SettingsSnapshot | undefined => {
    if (!client) {
      return undefined;
    }
    return {
      values: {
        baseUrl: client.baseUrl,
        defaultModel: localSettings.defaultModel,
        defaultEffort: localSettings.defaultEffort,
        dataDirectory: sidecar?.data_dir ?? "",
        port: sidecar?.port ? String(sidecar.port) : "",
      },
      tokenConfigured: sidecar?.token_configured ?? false,
    };
  }, [client, localSettings, sidecar]);

  useEffect(() => {
    setSettingsSnapshot(buildSettingsSnapshot());
  }, [buildSettingsSnapshot]);

  const saveSettings = useCallback(async (request: SettingsSaveRequest) => {
    const api = clientRef.current;
    if (!api) {
      throw new Error("Hive 客户端未连接，无法保存设置");
    }
    if (request.baseUrl !== api.baseUrl) {
      throw new Error(`Base URL 由本地 sidecar 管理，不可修改（当前 ${api.baseUrl}）`);
    }
    const next: LocalSettings = {
      defaultModel: request.defaultModel,
      defaultEffort: request.defaultEffort ?? "",
    };
    writeLocalSettings(next);
    setLocalSettings(next);
  }, []);

  const resetSettings = useCallback(() => {
    setSettingsSnapshot(buildSettingsSnapshot());
  }, [buildSettingsSnapshot]);

  const settingsActions: SettingsActions = useMemo(
    () => ({
      save: async (request: SettingsSaveRequest) => {
        setSavingSettings(true);
        try {
          await saveSettings(request);
        } finally {
          setSavingSettings(false);
        }
      },
      reset: async () => {
        setResettingSettings(true);
        try {
          resetSettings();
        } finally {
          setResettingSettings(false);
        }
      },
    }),
    [saveSettings, resetSettings],
  );

  const missionError: StoreError | null = snapshot.error;

  return {
    store,
    snapshot,
    bootState,
    bootError,
    boot,
    sidecar,
    client,
    models,
    modelsStatus,
    modelsError,
    missions: snapshot.missions,
    activeMissionId: snapshot.activeMissionId,
    missionsError,
    missionError,
    refreshMissions,
    selectMission,
    createMission,
    postMessage,
    onPostMessage,
    threadActions,
    threadActionError,
    loadingOlder,
    planControl,
    settingsSnapshot,
    settingsActions,
    savingSettings,
    resettingSettings,
    creatingMission,
    postingMessage,
  };
}

export type DesktopController = ReturnType<typeof useDesktop>;
