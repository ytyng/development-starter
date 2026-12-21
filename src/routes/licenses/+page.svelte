<script lang="ts">
  import { invoke } from "@tauri-apps/api/core";
  import { onMount } from "svelte";

  // development-starter's own MIT license, then THIRD-PARTY-NOTICES.txt (both embedded in the binary)
  let text = $state<string | null>(null);
  let error = $state<string | null>(null);

  onMount(async () => {
    try {
      text = await invoke<string>("third_party_notices");
    } catch (e) {
      error = String(e);
    }
  });
</script>

<main
  data-annotate="licenses"
  class="h-screen w-full overflow-hidden bg-gray-900 text-white flex flex-col"
>
  <div class="flex-1 min-h-0 overflow-auto p-4">
    {#if text !== null}
      <pre
        data-annotate="licenses-text"
        class="text-xs leading-relaxed text-gray-200 whitespace-pre-wrap break-words font-mono select-text">{text}</pre>
    {/if}
    {#if error}
      <div role="alert" class="text-sm text-red-400 break-words">{error}</div>
    {/if}
  </div>
</main>
