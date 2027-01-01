# Appendix — Visual guide 2026-12-07 · [← docs/BACKLOG.md](../BACKLOG.md) · [formal stories US-V01…US-V18](wizard-cli-flujo-consola.md)

> Common framework declared once (omitted inside each block): header `Tepochcalli [Wizard version] · Installed version [pyproject.toml version]`; navigation `↑/↓/Tab = move · Enter = choose · Esc = exit` (in operation views, no `Enter`); progress `[Spinner] - [Current stage nomenclature] - [ETA]` + `[Percentage completed] - [Progress bar]`; footer `⭐ https://github.com/Fisherk2/tepochcalli-opencode` · `✉️ dev@fisherk2.com`.
> In operation views, cancelling with ESC ⇒ rollback (V-18); in menus/prompts, `Esc` returns to the main menu without cancelling. Common warning before operating: `⚠️ Back up your vault in case of file corruption.`

## Views

### Main menu (No .tepochcalli/) - V-01

```text
Tepochcalli [Wizard version] · not installed · embedder: not configured  

[Place an ASCII separator]

 
📂 [Absolute directory]
✅ Directory ready to install

   🟢 Update - no installation yet [Blocked option]
   🟣 Change Embedder - no installation yet [Blocked option]
   🔴 Remove - no installation yet [Blocked option]
-> 🔵 Install 
   🟠 Exit

```

> Note: The arrow is the selector

### Main menu (There is .tepochcalli/ and it is an old version) - V-02

```text
Tepochcalli [Wizard version] · Installed version [pyproject.toml version] · embedder: [If it is configured, show which model is configured and how it is running (cuda/cpu/api), if it is not configured, show "⚠️ Not configured, select Change Embedder to set a model for RAG embeddings"] 

[Place an ASCII separator]


📂 [Absolute directory]
🔃 Directory ready to update to [Wizard version]

   🟢 Update - [Wizard version]
   🟣 Change Embedder - [If it is configured, show which model is configured and how it is running (cuda/cpu/api), if it is not configured, show "⚠️ No Embedder model"]
-> 🔴 Remove - [pyproject.toml installed version]
   🔵 Install [Blocked option] 
   🟠 Exit

```

> Note: The pyproject.toml is from .tepochcalli/, you should only extract the version from that directory.

### Main menu (There is .tepochcalli/ and it is the current version) - V-03

```text
Tepochcalli [Wizard version] · Installed version [pyproject.toml version] · embedder: [If it is configured, show which model is configured and how it is running (cuda/cpu/api), if it is not configured, show "⚠️ Not configured, select Change Embedder to set a model for RAG embeddings"] 

[Place an ASCII separator]


📂 [Absolute directory]
✔️ The directory has the latest installed version [pyproject.toml version]

   🟢 Update - [Blocked option]
   🟣 Change Embedder - [If it is configured, show which model is configured and how it is running (cuda/cpu/api), if it is not configured, show "⚠️ No Embedder model"]
-> 🔴 Remove - [pyproject.toml installed version]
   🔵 Install [Blocked option] 
   🟠 Exit

```

> Note: The pyproject.toml is from .tepochcalli/, you should only extract the version from that directory.

### Main menu (There is .tepochcalli/ and it is a future version) - V-04

```text
Tepochcalli ⚠️[Wizard version] · Installed version [pyproject.toml version] · embedder: [If it is configured, show which model is configured and how it is running (cuda/cpu/api), if it is not configured, show "⚠️ Not configured, select Change Embedder to set a model for RAG embeddings"] 

[Place an ASCII separator]


📂 [Absolute directory]
❌ You have a newer version than the one this installer provides, make sure to run 

uvx --refresh tepochcalli 
or
uvx tepochcalli@latest


   🟢 Update - ⚠️[Wizard version]
   🟣 Change Embedder - [If it is configured, show which model is configured and how it is running (cuda/cpu/api), if it is not configured, show "⚠️ No Embedder model"]
-> 🔴 Remove - [pyproject.toml installed version]
   🔵 Install [Blocked option] 
   🟠 Exit

```

> Note: Do not block Update in case the user wants to install an older version of the project.

### Confirmation - V-05

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ ❔ Confirmation ❔ ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 


📂 [Absolute directory] -> Summary of changes:

[List of changes to be made with relevant information]

❔ Do you want [Action]? 

-> Yes
   No


```

> Note: If the user selects no, they must return to the main menu screen

### View when the user selects 🟢 Update in the main menu and selects YES on the confirmation screen - V-06

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟢 Update 🟢 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> The following files/directories will be replaced and updated:

[List the files/directories to touch]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Updating ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Installer logs]

```

> Note: If the user cancels, it must take them to the rollback screen (V-18).

### View when the user selects 🟣 Change Embedder - V-07

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> Your embedder model [is NOT configured/is configured]

[List installed models in MODEL_DIR]

- Model: [Active model name]
- Weight:[in megabytes]
- ID (HuggingFace): [HuggingFace ID]
- Execution: [API/CUDA/CPU]
- RAM: [Show the host's total RAM memory]
- VRAM: [Show the host GPU VRAM]
- CPU: [Show the host processor]
- Recommended:✅/⚠️/⛔ [Set it depending on the model weight and the host hardware]

What do you want to configure?

-> Change Model - Local or API Key
   Change execution mode - CUDA or CPU [Block option if there is no locally configured model]
   Delete Local Model - [Model name, Block option if there is no locally configured model]
   Cancel


```

> Note: If the user selects cancel, they must return to the main menu screen.

### The user selects Change execution mode - V-08

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> Your embedder model is configured as [CPU/CUDA]

- Model: [Model name]
- Weight:[in megabytes]
- ID (HuggingFace): [HuggingFace ID]
- Execution: [API/CUDA/CPU]
- RAM: [Show the host's total RAM memory]
- VRAM: [Show the host GPU VRAM]
- CPU: [Show the host processor]
- Recommended:✅/⚠️/⛔ [Set it depending on the model weight and the host hardware]

How do you want to run it?

-> CPU - Use processor
   CUDA - Use GPU
   Cancel

```

> Note: If the user selects cancel, they must return to the main menu screen.

### View when the user selects 🟣 Change Embedder in the main menu, selects delete model and afterwards selects YES on the confirmation screen - V-09

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> The following files/directories will be replaced and updated:

[List the files/directories to touch]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Deleting Model ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Installer logs]

```

> Note: If the user cancels, it must take them to the rollback screen (V-18).

### The user selects Change model (execution mode: CPU/CUDA/API) - V-10

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> Your embedder model [is NOT configured/is configured]

- Model: [Model name]
- Weight:[in megabytes]
- ID (HuggingFace): [HuggingFace ID]
- Execution: [API/CUDA/CPU]
- RAM: [Show the host's total RAM memory]
- VRAM: [Show the host GPU VRAM]
- CPU: [Show the host processor]
- Recommended:✅/⚠️/⛔ [Set it depending on the model weight and the host hardware]

How do you want to run it?

-> CPU - Use processor
   CUDA - Use GPU
   API Key - Use OpenAI’s Embeddings API
   Cancel

```

> Note: If the user selects cancel, they must return to the main menu screen.

### The user enters the HuggingFace model ID - V-11

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 


📂 [Absolute directory] -> The following files/directories will be replaced and updated:

[List the files/directories to touch]

Enter the HuggingFace embedder model ID (e.g. ibm-granite/granite-embedding-311m-multilingual-r2):

▶️ [Modifiable single-line text input, where the user must enter the model ID, you must sanitize it so it only accepts available HuggingFace Embedded model IDs (Tag https://huggingface.co/models?other=embeddings, https://huggingface.co/models?other=text-embeddings-inference, https://huggingface.co/models?other=text-embeddings, https://huggingface.co/models?other=embedding)]

⚠️ Only models with the embedding tags on HuggingFace are accepted, make sure to enter a valid model, if any error occurs in document processing, change the model.

-> Accept
   Cancel

```

> Note: If the user presses Cancel, they must return to the main menu screen.

### The user selects API Key - V-12

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> The following files/directories will be replaced and updated:

[List the files/directories to touch]

Provider base URL (optional; e.g. https://openrouter.ai/api/v1/ — leave empty for the provider default, without /embeddings) [Modifiable single-line text input: single dialoguer prompt with label+example+help, no prior label or duplicated line]

Embedding model ID (e.g. nvidia/nemotron-3.5-embed-8b:free) [Modifiable single-line text input: single dialoguer prompt with label+example+help, no duplicated line]

API Key (not shown on screen) [Modifiable single-line secret text: input_secret prompt, no echo]

⚠️ Only models dedicated to embedding are accepted, if any error occurs in document processing, change the model, your secret will be stored in [Directory where the configuration file is located] in case you want to rotate keys, every time you change model, you must re-index all your materials with `index_refresh()`.

-> Accept
   Cancel

```

> Note: If the user presses Cancel, they must return to the main menu screen. Each field is asked only once, in base→ID→key order, with the single prompt carrying label+example+help (D-UI1: no prior labels or duplicated “▶️ Type…” lines; on an invalid value it repaints with a static ⚠️ with no echo of what was typed — never of the key — and re-asks the same prompt; Esc exits). On pressing “Test model”, the view is cleared and shows V-13-style progress —“Testing embedded model” operation, host-only log line `POST {host}/embeddings — 1 call`— during the single call; when it finishes, the result panel (Embedding OK dims/latency, or ⚠️ for the retained cause) is repainted clean before Accept/Cancel (D-PROBE, spec-installer-wizard §Amendment beta.18).

### The user must select whether to check the embedded model's functionality or not (embed-check) - V-20

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🧪 Test Model Embedder 🧪 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> The model [active embedded model ID] will be checked to see if it is functional in the RAG, do you want to run those tests?:

⚠️ The duration of the tests can reach up to 30 minutes depending on the installed model.

-> Skip
   Test Embedded Model

```

> Note: If the user presses ESC, it must take them to the rollback screen (V-18).

### View when the user selects 🟣 Change Embedder in the main menu, selects change model, selects local model (CPU/CUDA) and afterwards selects YES on the confirmation screen - V-13

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> The following files/directories will be replaced and updated:

[List the files/directories to touch]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Downloading ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Installer logs]

```

> Note: If the user cancels, it must take them to the rollback screen (V-18).

### View when the user selects 🔵 Install - V-14

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔵 Install 🔵 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 


📂 [Absolute directory] -> The target vault will install the following files:

[List the files that will be installed in the vault]

💻 Available hardware:
- RAM: [Show the host's total RAM memory]
- VRAM: [Show the host GPU VRAM]
- CPU: [Show the host processor]

How do you want to run the embedder model?

-> CPU - Use processor
   CUDA - Use GPU
   API Key - Use OpenAI’s Embeddings API
   Configure later - ⚠️ You need a model for indexing
   Cancel

```

> Note: If the user selects cancel, they must return to the main menu screen, if they select configure later, it goes directly to V-15.

### View when the user selects 🔵 Install in the main menu, selects the model and afterwards selects YES on the confirmation screen - V-15

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔵 Install 🔵 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> The following files/directories will be installed in your vault:

[List the files/directories to touch]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Installing ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Installer logs]

```

> Note: If the user cancels, it must take them to the rollback screen (V-18).

### Dependency management - V-19

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 📦 Dependencies 📦 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 


📂 [Absolute directory] -> Dependencies that will be downloaded:

[List all the dependencies that will be downloaded]

❔ Do you accept installing these dependencies? 

-> Yes
   No

⚠️ None of these libraries will be installed directly on your host, a .venv will be generated automatically in .tepochcalli/.

```

> Note: If the user cancels or selects No, it must take them to the rollback screen (V-18).

### View when the user selects 🔴 Remove in the main menu and selects YES on the confirmation screen - V-16

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔴 Remove 🔴 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  


📂 [Absolute directory] -> The following files/directories will be deleted from your vault:

[List the files/directories/models to delete]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Uninstalling ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




[Installer logs]

```

> Note: If the user cancels, it must take them to the rollback screen (V-18).

### Final summary - V-17

```text


🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙 📋 Summary 📋 🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙  


📂 [Absolute directory] -> The following files/directories were modified:

[List the files/directories that were modified]

🎉 You performed the [Update/Install/Remove/Change Embedder] successfully 🎉

Thank you for using Tepochcalli

-> Exit
   Go to menu

```

> Note: If the user selected Configure later on view V-14, you must put this warning message: ⚠️ The RAG will not work unless you add a model in [Directory where the embedded model must be installed] and configure it in tepochcalli.toml (see tepochcalli.toml.example). Moreover, if no .venv is detected in .tepochcalli/ , suggest the user run commands to create the .venv and install the dependencies in that .venv (Provide them with the correct commands to do so).

### Cancellation rollback - V-18

```text

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ ⚠️ Rollback ⚠️ ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 

📂 [Absolute directory] -> The following files/directories will be restored to their original version:

[List the files/directories to touch]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Rollback [Elapsed timer from 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 




⚠️ In case of corruption, restore the vault with your backup.

[Installer logs]

```

> Note: The user cannot cancel with ESC until the Rollback finishes, when the rollback finishes, return to the main menu.

## Appflow

🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-19 -> V-15 -> V-20 -> V-15 -> V-17
🟣 Change Embedder (change model): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-20 -> V-13 -> V-17
🟣 Change Embedder (delete model): V-07 -> V-05 -> V-09 -> V-17
🟣 Change Embedder (change execution): V-07 -> V-08 -> V-17
🟢 Update: V-05 -> V-06 -> V-19 -> V-06 -> V-17
🔴 Remove: V-05 -> V-16 -> V-17
