# Apéndice — instantánea del dueño 2026-12-01 (flujo consola) · [← docs/BACKLOG.md](../BACKLOG.md) · [historias formales US-V01…US-V18](wizard-cli-flujo-consola.md)

```text
**Menu principal (No hay .tepochcalli/) - V-01**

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

> Nota: La flecha es el seleccionador

---
**Menu principal (Hay .tepochcalli/ y es version antigua) - V-02**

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

> Nota: El pyproject.toml es de .tepochcalli/, solo debes extraer la version de ese directorio.


---
**Menu principal (Hay .tepochcalli/ y es version actual) - V-03**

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

> Nota: El pyproject.toml es de .tepochcalli/, solo debes extraer la version de ese directorio.

---
**Menu principal (Hay .tepochcalli/ y es version futura) - V-04**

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

> Nota: No bloquear Update en caso de que el usuario quiera instalar una version anterior del proyecto.

---
**Confirmación - V-05**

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

> Nota: Si el usuario selecciona no, debera regresar a la pantalla del menu principal

---
**Vista cuando el usuario seleccione 🟢 Update en el menu principal y selecciona SI en la pantalla de confirmacion - V-06**

Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟢 Update 🟢 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Actualizando [Cronometro transcurrido a partir de 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Barra de progreso] - [Porcentaje completado]

[Spiner]
[Logs del instalador]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback.


---
**Vista cuando el usuario seleccione 🟣 Change Embedder - V-07**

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

¿Que desea configurar?

-> Cambiar Modelo - Local o API Key
   Cambiar modo de ejecución - CUDA o CPU [Bloquear opcion en caso de no haber modelo configurado localmente]
   Eliminar Modelo Local - [Nombre del modelo, Bloquear opcion en caso de no haber modelo configurado localmente]
   Cancelar

⚠️ Realiza backup de tu vault en caso de corrupción de ficheros.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

**El usuario selecciona Cambiar modo de ejecución - V-08**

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

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

**Vista cuando el usuario seleccione 🟣 Change Embedder en el menu principal, selecciona eliminar modelo y después selecciona SI en la pantalla de confirmacion - V-09**

Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Borrando Modelo [Cronometro transcurrido a partir de 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Barra de progreso] - [Porcentaje completado]

[Spiner]
[Logs del instalador]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback.

**El usuario selecciona Cambiar modelo - V-10**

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

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

**El usuario selecciona CPU/CUDA - V-11**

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

> Nota: Si el usuario presiona Cancelar, debera regresar a la pantalla del menu principal.

**El usuario selecciona API Key - V-12**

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

> Nota: Si el usuario presiona Cancelar, debera regresar a la pantalla del menu principal.

**Vista cuando el usuario seleccione 🟣 Change Embedder en el menu principal, selecciona cambiar modelo, seleccione modelo local (CPU/CUDA) y después selecciona SI en la pantalla de confirmacion - V-13**

Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🟣 Change Embedder 🟣 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran remplazados y actualizados:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Descargando [Cronometro transcurrido a partir de 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Barra de progreso] - [Porcentaje completado] - [Velocidad de descarga]

[Spiner]
[Logs del instalador]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback.


---
**Vista cuando el usuario seleccione 🔵 Install - V-14**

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
   Cancelar

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com

> Nota: Si el usuario selecciona cancelar, debera regresar a la pantalla del menu principal.

**Vista cuando el usuario seleccione 🔵 Install en el menu principal, seleccione el modelo y después selecciona SI en la pantalla de confirmacion - V-15**

Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔵 Install 🔵 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Enter = elegir · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran instalados en tu vault:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Instalando [Cronometro transcurrido a partir de 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Barra de progreso] - [Porcentaje completado] - [Velocidad de descarga]

[Spiner]
[Logs del instalador]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback.

---
**Vista cuando el usuario seleccione 🔴 Remove en el menu principal y selecciona SI en la pantalla de confirmacion - V-16**

Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ 🔴 Remove 🔴 ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤  

↑/↓/Tab = mover · Esc = salir

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios seran eliminados de tu vault:

[Listar ficheros/directorios a borrar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Desinstalando [Cronometro transcurrido a partir de 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Barra de progreso] - [Porcentaje completado]

[Spiner]
[Logs del instalador]

⚠️ Si decides cancelar con ESC, el instalador entrara en modo rollback y descartara todos los cambios realizados, la version [Version del pyproject.toml] y tus documentos volverán a su estado original.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com

> Nota: Si el usuario cancela, debera llevarlo a la pantalla de rollback.


---
**Resumen final - V-17**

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

---
**Rollback de cancelación - V-18**

Tepochcalli [Version del wizard] · Version instalada [Version del pyproject.toml]

◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ ⎡ ⚠️ Rollback ⚠️ ⎦ ◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤◢◤ 

📂 [Directorio absoluto] -> Los siguientes ficheros/directorios serán restaurados a su version original:

[Listar ficheros/directorios a tocar]

▏▎▍▌▋▊▉▉▉▉▉▉▉▉ Rollback [Cronometro transcurrido a partir de 00:00] ▉▉▉▉▉▉▉▉▉▊▋▌▍▎▏ 

[Barra de progreso] - [Porcentaje completado]

[Spiner]
[Logs del instalador]

⚠️ En caso de corrupción, restaura el vault con tu backup.

⭐ https://github.com/Fisherk2/tepochcalli-opencode
✉️ dev@fisherk2.com

> Nota: El usuario no puede cancelar hasta que termine el Rollback, el rollback no debe tomar mas de 15 segundos, y si tarda, deberás explicar el porque tarda mucho en el log, cuando termine el rollback, regresar al menu principal.

---
**Workflow**
🔵 Install: V-14 -> V-11/12 -> V-05 -> V-15 -> V-17
🟣 Change Embedder (cambiar modelo): V-07 -> V-10 -> V-11/12 -> V-05 -> V-13 -> V-17
🟣 Change Embedder (borrar modelo): V-07 -> V-05 -> V-09 -> V-17
🟣 Change Embedder (cambiar ejecución): V-07 -> V-08 -> V-17
🟢 Update: V-05 -> V-06 -> V-17
🔴 Remove: V-05 -> V-16 -> V-17
```
