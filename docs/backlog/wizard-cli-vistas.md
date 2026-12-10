# Apéndice — Guía visual 2026-12-07 · [← docs/BACKLOG.md](../BACKLOG.md) · [historias formales US-V01…US-V18](wizard-cli-flujo-consola.md)

> Formato alineado a markdownlint 2026-12-07 (solo estructura; contenido del dueño intacto).

## Vistas

### Menu principal (No hay .tepochcalli/) - V-01

```text
Tepochcalli [Version del wizard] · sin instalar · embedder: sin configurar  

[Colocar un separador con ASCII]

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto]
✅ Directorio listo para instalar

   🟢 Update - no hay instalación aún [Opción bloqueada]
   🟣 Change Embedder - no hay instalación aún [Opción bloqueada]
   🔴 Remove - no hay instalación aún [Opción bloqueada]
-> 🔵 Install 
   🟠 Exit

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: La flecha es el seleccionador

---

### Menu principal (Hay .tepochcalli/ y es version antigua) - V-02

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml] · embedder: [Si esta configurada, mostrar que modelo esta configurada y en como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No configurada, selecciona Change Embedder para establecer un modelo para embebidos del RAG"] 

[Colocar un separador con ASCII]

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto]
🔃 Directorio listo para actualizar a [Version del wizard]

   🟢 Update - [Version del wizard]
   🟣 Change Embedder - [Si esta configurada, mostrar que modelo esta configurada y como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No hay modelo Embedder"]
-> 🔴 Remove - [Version instalada del pyproject.toml]
   🔵 Install [Opción bloqueada] 
   🟠 Exit

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: El pyproject.toml es de .tepochcalli/, solo debes extraer la version de ese directorio.

---

### Menu principal (Hay .tepochcalli/ y es version actual) - V-03

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml] · embedder: [Si esta configurada, mostrar que modelo esta configurada y en como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No configurada, selecciona Change Embedder para establecer un modelo para embebidos del RAG"] 

[Colocar un separador con ASCII]

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto]
✔️ El directorio tiene la ultima version instalada [Version del pyproject.toml]

   🟢 Update - [Opción bloqueada]
   🟣 Change Embedder - [Si esta configurada, mostrar que modelo esta configurada y como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No hay modelo Embedder"]
-> 🔴 Remove - [Version instalada del pyproject.toml]
   🔵 Install [Opción bloqueada] 
   🟠 Exit

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: El pyproject.toml es de .tepochcalli/, solo debes extraer la version de ese directorio.

---

### Menu principal (Hay .tepochcalli/ y es version futura) - V-04

```text
Tepochcalli ⚠️[Version del wizard] · Version instalada [Version del pyproject.toml] · embedder: [Si esta configurada, mostrar que modelo esta configurada y en como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No configurada, selecciona Change Embedder para establecer un modelo para embebidos del RAG"] 

[Colocar un separador con ASCII]

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto]
❌ Tienes una version mas nueva que el que proporciona este instalador, asegurate de ejecutar 

uvx --refresh tepochcalli 
ó
uvx tepochcalli@latest


   🟢 Update - ⚠️[Version del wizard]
   🟣 Change Embedder - [Si esta configurada, mostrar que modelo esta configurada y como esta corriendo (cuda/cpu/api), si no esta configurada, mostrar "⚠️ No hay modelo Embedder"]
-> 🔴 Remove - [Version instalada del pyproject.toml]
   🔵 Install [Opción bloqueada] 
   🟠 Exit

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: No bloquear Update en caso de que el usuario quiera instalar una version anterior del proyecto.

---

### Confirmación - V-05

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ ❔ Confirmación ❔ ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Resumen de cambios:

[Lista de cambios que se realizaran con información relevante]

❔ ¿Deseas [Acción]? 

-> Si
   No

⚠️ Realiza backup de tu vault en caso de corrupción de ficheros.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario selecciona no, debera regresar a la pantalla del menu principal

---

### Vista cuando el usuario seleccione 🟢 Update en el menu principal y selecciona SI en la pantalla de confirmacion - V-06

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟢 Update 🟢 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Actualizando ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Spiner] - [Nomenclatura de la etapa actual] - [ETA]

[Porcentaje completado] - [Barra de progreso]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

---

### Vista cuando el usuario seleccione 🟣 Change Embedder - V-07

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Tu modelo embedder [NO esta configurado/esta configurado]

[Listar modelos instalados en MODEL_DIR]

- Modelo: [Nombre del modelo activo]
- Peso:[en megabytes]
- ID (HuggingFace): [ID de huggingface]
- Ejecucion: [API/CUDA/CPU]
- RAM: [Mostrar memoria total RAM del host]
- VRAM: [Mostrar VRAM del GPU host]
- CPU: [Mostrar procesador del host]
- Recomendable:✅/⚠️/⛔ [Establecelo dependiendo del peso del modelo y el hardware del host]

¿Que desea configurar?

-> Cambiar Modelo - Local o API Key
   Cambiar modo de ejecución - CUDA o CPU [Bloquear opcion en caso de no haber modelo configurado localmente]
   Eliminar Modelo Local - [Nombre del modelo, Bloquear opcion en caso de no haber modelo configurado localmente]
   Cancelar

⚠️ Realiza backup de tu vault en caso de corrupción de ficheros.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

### El usuario selecciona Cambiar modo de ejecución - V-08

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Tu modelo embedder esta configurado como [CPU/CUDA]

- Modelo: [Nombre del modelo]
- Peso:[en megabytes]
- ID (HuggingFace): [ID de huggingface]
- Ejecucion: [API/CUDA/CPU]
- RAM: [Mostrar memoria total RAM del host]
- VRAM: [Mostrar VRAM del GPU host]
- CPU: [Mostrar procesador del host]
- Recomendable:✅/⚠️/⛔ [Establecelo dependiendo del peso del modelo y el hardware del host]

¿Como deseas correrlo?

-> CPU - Usar procesador
   CUDA - Usar GPU
   Cancelar

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

### Vista cuando el usuario seleccione 🟣 Change Embedder en el menu principal, selecciona eliminar modelo y después selecciona SI en la pantalla de confirmacion - V-09

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Borrando Modelo ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Spiner] - [Nomenclatura de la etapa actual] - [ETA]

[Porcentaje completado] - [Barra de progreso]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

### El usuario selecciona Cambiar modelo - V-10

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Tu modelo embedder [NO esta configurado/esta configurado]

- Modelo: [Nombre del modelo]
- Peso:[en megabytes]
- ID (HuggingFace): [ID de huggingface]
- Ejecucion: [API/CUDA/CPU]
- RAM: [Mostrar memoria total RAM del host]
- VRAM: [Mostrar VRAM del GPU host]
- CPU: [Mostrar procesador del host]
- Recomendable:✅/⚠️/⛔ [Establecelo dependiendo del peso del modelo y el hardware del host]

¿Como deseas correrlo?

-> CPU - Usar procesador
   CUDA - Usar GPU
   API Key - Usar OpenAI’s Embeddings API
   Cancelar

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

### El usuario selecciona CPU/CUDA - V-11

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

Ingrese ID del modelo embedder de HuggingFace (e.g. ibm-granite/granite-embedding-311m-multilingual-r2):

▶️ [Input text modificable de una linea, donde el usuario debera ingresar el ID del modelo, deberas sanitizarla para que solo acepte IDs disponibles de modelos Embedded de HugginFace (Etiqueta https://huggingface.co/models?other=embeddings, https://huggingface.co/models?other=text-embeddings-inference, https://huggingface.co/models?other=text-embeddings, https://huggingface.co/models?other=embedding)]

⚠️ Solo se acepta modelos que tenga las etiquetas de embedding en HuggingFace, asegurate de ingresar un modelo valido, si ocurre algun error en el procesado de documentos, cambia de modelo.

-> Aceptar
   Cancelar

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario presiona Cancelar, debera regresar a la pantalla del menu principal.

### El usuario selecciona API Key - V-12

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

Ingrese ID del modelo embedder de tu OpenAI API (e.g. qwen3-embedding-8b):

▶️ [Input text modificable de una linea, donde el usuario debera ingresar el ID del modelo]

API Key: 

▶️ [Secret text modificable de una linea, donde el usuario debera ingresar el API_KEY de su proveedor]

⚠️ Solo se acepta modelos dedicados al embedding, si ocurre algún error en el procesado de documentos, cambia de modelo, tu secret estará guardado en [Directorio donde se encuentra el archivo de configuración] en caso de que quieras rotar llaves.

-> Aceptar
   Cancelar

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario presiona Cancelar, debera regresar a la pantalla del menu principal.

### El usuario debe seleccionar si checar funcionalidad del modelo embebido o no (embed-check) - V-20

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🧪 Test Model Embedder 🧪 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> El modelo [id del modelo embebido activo] sera revisado para ver si es funcional en el RAG, ¿deseas ejecutar dichas pruebas?:

⚠️ La duracion de las pruebas pueden alcanzar una duracion de hasta 30 minutos dependiendo del modelo instalado.

-> Saltar
   Probar Modelo Embebido

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario presiona ESC, debera llevarlo a la pantalla de rollback (V-18).

### Vista cuando el usuario seleccione 🟣 Change Embedder en el menu principal, selecciona cambiar modelo, seleccione modelo local (CPU/CUDA) y después selecciona SI en la pantalla de confirmacion - V-13

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Descargando ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Spiner] - [Nomenclatura de la etapa actual] - [ETA]

[Porcentaje completado] - [Barra de progreso]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

---

### Vista cuando el usuario seleccione 🔵 Install - V-14

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔵 Install 🔵 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> El vault destino instalara los siguientes ficheros:

[Listar ficheros que seran instalados en el vault]

💻 Hardware disponible:
- RAM: [Mostrar memoria total RAM del host]
- VRAM: [Mostrar VRAM del GPU host]
- CPU: [Mostrar procesador del host]

¿Como deseas correr el modelo embedder?

-> CPU - Usar procesador
   CUDA - Usar GPU
   API Key - Usar OpenAI’s Embeddings API
   Configurar mas tarde - ⚠️ Necesitas modelo para indexación
   Cancelar

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal, si selecciona configurar mas tarde, pasara directamente a V-15.

### Vista cuando el usuario seleccione 🔵 Install en el menu principal, seleccione el modelo y después selecciona SI en la pantalla de confirmacion - V-15

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔵 Install 🔵 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran instalados en tu vault:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Instalando ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Spiner] - [Nomenclatura de la etapa actual] - [ETA]

[Porcentaje completado] - [Barra de progreso]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

### Gestión de dependencias - V-19

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 📦 Dependencias 📦 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Dependencias que serán descargadas:

[Listar todas las dependencias que se descargaran]

❔ ¿Aceptas instalar estas dependencias? 

-> Si
   No

⚠️ Ninguna de estas librerias se instalaran en tu host directamente, se generara un .venv automaticamente en .tepochcalli/.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario cancela o selecciona No, debera llevarlo a la pantalla de rollback (V-18).

---

### Vista cuando el usuario seleccione 🔴 Remove en el menu principal y selecciona SI en la pantalla de confirmacion - V-16

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔴 Remove 🔴 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran eliminados de tu vault:

[Listar ficheros/directorios/modelos a borrar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Desinstalando ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Spiner] - [Nomenclatura de la etapa actual] - [ETA]

[Porcentaje completado] - [Barra de progreso]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

[Logs del instalador]

```

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback (V-18).

---

### Resumen final - V-17

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]


🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙 📋 Resumen 📋 🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙🮙🮘🮙🮘🮙  

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios fueron modificados:

[Listar ficheros/directorios que fueron modifcados]

🎉 Realizaste el [Update/Install/Remove/Change Embedder] exitosamente 🎉

Gracias por usar Tepochcalli

-> Salir
   Ir al menú

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com
```

> Nota: Si el usuario selecciono Configurar mas tarde de la vista V-14, deberas poner este mensaje de advertencia: ⚠️ El RAG no funcionara a menos que añadas un modelo en [Directorio donde se debe instalar el modelo embebido] y lo configures en tepochcalli.toml (ver tepochcalli.toml.example). Ademas, si no se detecta un .venv en .tepochcalli/ , sugiere al usuario ejecutar comandos para crear el .venv e instalar las dependencias en dicho .venv (Proporcionale los comandos correctos para realizarlo).
---

### Rollback de cancelación - V-18

```text
Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ ⚠️ Rollback ⚠️ ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios serán restaurados a su version original:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Rollback [Cronometro transcurrido a partir de 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Spiner] - [Nomenclatura de la etapa actual] - [ETA]

[Porcentaje completado] - [Barra de progreso]

⚠️ En caso de corrupción, restaura el vault con tu backup.

[Logs del instalador]

```

> Nota: El usuario no puede cancelar con ESC hasta que termine el Rollback, cuando termine el rollback, regresar al menu principal.

---

## Appflow

🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-19 -> V-15 -> V-20 -> V-15 -> V-17
🟣 Change Embedder (cambiar modelo): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-20 -> V-13 -> V-17
🟣 Change Embedder (borrar modelo): V-07 -> V-05 -> V-09 -> V-17
🟣 Change Embedder (cambiar ejecución): V-07 -> V-08 -> V-17
🟢 Update: V-05 -> V-06 -> V-19 -> V-06 -> V-17
🔴 Remove: V-05 -> V-16 -> V-17
