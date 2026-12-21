<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";
  import { builtLine } from "$lib/built";

  interface AboutInfo {
    version: string;
    // Seconds since 1970 (UTC)
    built_at: number;
    // The OS's abbreviation of the local time zone at that time; null on Windows
    zone: string | null;
  }

  let info = $state<AboutInfo | null>(null);
  let error = $state<string | null>(null);

  onMount(async () => {
    try {
      info = await invoke<AboutInfo>("about_info");
    } catch (e) {
      error = String(e);
    }
  });
</script>

<main
  data-annotate="about"
  class="h-screen w-full overflow-hidden bg-gray-900 text-white flex flex-col items-center justify-center gap-3 p-6 text-center select-text"
>
  <div class="text-lg font-medium">development-starter</div>
  {#if info}
    <div class="text-sm text-gray-300 leading-relaxed">
      <div data-annotate="about-version">Version {info.version}</div>
      <div data-annotate="about-built">
        {builtLine(new Date(info.built_at * 1000), info.zone)}
      </div>
    </div>
  {/if}
  {#if error}
    <div role="alert" class="text-sm text-red-400 break-words">{error}</div>
  {/if}
</main>
