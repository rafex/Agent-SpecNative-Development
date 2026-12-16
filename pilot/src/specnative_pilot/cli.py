from __future__ import annotations

import argparse
import os
from pathlib import Path

from .config import effective_reasoning_effort, load_config
from .controller import Controller
from .database import database_path
from .failure_log import record_failure
from .mcp_check import AgentMcpTestError, check_agent_mcp
from . import __version__
from .mcp_discovery import resolve_project_repo
from .provider_check import ProviderModelListError, ProviderTestError, check_provider, list_provider_models
from .secret_setup import SecretSetupError, authenticate, initialize_secrets
from .secrets import SecretResolutionError, credential_setup_message, missing_credential_names, resolve_credentials


def main(preflight_default: bool = False) -> int:
    parser = argparse.ArgumentParser(description="Piloto interactivo de definición SpecNative")
    parser.add_argument("--version", action="version", version=f"%(prog)s {__version__}")
    parser.add_argument("command", nargs="?", choices=["setup", "secrets", "history", "models", "index"], help="Acción administrativa del proyecto")
    parser.add_argument("subcommand", nargs="?", choices=["init", "list", "export", "clear", "build", "status", "search"], help="Subcomando administrativo")
    parser.add_argument("query", nargs="?", help="Texto que busca `asn index search`")
    parser.add_argument("--limit", type=int, default=5, help="Resultados de `asn index search`")
    parser.add_argument("--repo", type=Path, help="Repositorio destino (por defecto, cwd o su proyecto SpecNative)")
    parser.add_argument("--auth", action="store_true", help="Configura credenciales ASN cifradas con SOPS/age")
    parser.add_argument("--test", action="store_true", help="Valida URL, modelo y token con una petición corta vía curl")
    parser.add_argument("--test-mcp", action="store_true", help="Prueba el ciclo del agente con el catálogo MCP seguro real")
    parser.add_argument("--test-embeddings", action="store_true", help="Valida endpoint, modelo y credencial de embeddings")
    parser.add_argument("--clients", choices=["all", "codex", "claude", "opencode"], default="all")
    parser.add_argument("--backend", choices=["sops", "gopass"], help="Backend para `asn secrets init`")
    parser.add_argument("--prefix", help="Prefijo de referencias para gopass")
    parser.add_argument("--output", type=Path, help="Destino JSONL de `asn history export` (por defecto stdout)")
    parser.add_argument("--yes", action="store_true", help="Confirma `asn history clear` sin preguntar")
    parser.add_argument("--initiative")
    parser.add_argument("--config", type=Path)
    parser.add_argument("--question-mode", choices=["single", "batch"])
    parser.add_argument("--mcp-python", type=Path, help="Python que ejecuta el MCP externo")
    parser.add_argument("--mcp-script", type=Path, help="Script del MCP externo")
    parser.add_argument("--secrets-backend", choices=["auto", "none", "sops", "gopass"])
    parser.add_argument("--secrets-file", type=Path, help="Archivo SOPS de credenciales")
    parser.add_argument("--gopass-file", type=Path, help="Archivo de referencias gopass")
    parser.add_argument(
        "--preflight",
        action="store_true",
        default=preflight_default,
        help="Valida el contexto antes de iniciar el modelo",
    )
    args = parser.parse_args()
    if sum((args.test, args.test_mcp, args.test_embeddings)) > 1:
        parser.error("--test, --test-mcp y --test-embeddings son pruebas independientes y no se pueden combinar")
    if (args.test or args.test_mcp or args.test_embeddings) and (args.command is not None or args.subcommand is not None or args.auth):
        parser.error("las pruebas no se combinan con comandos administrativos ni --auth")
    if args.auth:
        if args.command is not None or args.subcommand is not None:
            parser.error("`--auth` no se combina con otro comando")
        try:
            changed, cancelled = authenticate(
                args.repo,
                confirm_replace=lambda prompt: input(f"{prompt} [s/N] ").strip().lower() in {"s", "si", "sí", "y", "yes"},
            )
        except KeyboardInterrupt:
            print("\nAutenticación cancelada.")
            return 0
        except (OSError, SecretSetupError, ValueError) as error:
            print(f"Error configurando autenticación ASN: {error}")
            return 2
        if cancelled:
            print("Autenticación cancelada; no se modificó ningún archivo.")
            return 0
        scope = f"el proyecto {args.repo.resolve()}" if args.repo else "tu usuario"
        print(f"API key cifrada y configuración ASN actualizada para {scope}.")
        for path in changed:
            print(f"- {path}")
        return 0
    if args.command == "secrets":
        if args.subcommand != "init":
            parser.error("usa `asn secrets init --backend sops|gopass`")
        if args.backend is None:
            parser.error("`asn secrets init` requiere --backend sops o --backend gopass")
        repo = args.repo.resolve() if args.repo else Path.cwd()
        try:
            changed, instructions = initialize_secrets(
                repo,
                args.backend,
                secrets_file=args.secrets_file,
                gopass_file=args.gopass_file,
                prefix=args.prefix,
            )
        except (OSError, SecretSetupError, ValueError) as error:
            print(f"Error configurando secretos ASN: {error}")
            return 2
        print(f"Backend de secretos `{args.backend}` configurado en {repo}.")
        for path in changed:
            print(f"- {path.relative_to(repo)}")
        if instructions:
            print("\nRegistra las referencias gopass con:")
            for instruction in instructions:
                print(f"  {instruction}")
        return 0
    if args.command == "history":
        if args.subcommand not in {"list", "export", "clear"}:
            parser.error("usa `asn history list|export|clear`")
        if args.test or args.test_mcp or args.auth:
            parser.error("`history` no se combina con pruebas ni autenticación")
        from .history import HistoryStore

        repo = args.repo.resolve() if args.repo else resolve_project_repo(Path.cwd())
        history = HistoryStore(database_path(repo, "memory"))
        if args.subcommand == "list":
            records = history.list_records()
            print(f"Llamadas al modelo: {len(records['calls'])}; turnos guardados: {len(records['turns'])}")
            for call in records["calls"]:
                status = "ok" if call["success"] else str(call["error_type"] or "error")
                request_type = call.get("request_type") or "chat"
                cached = f"  caché={call['cached_tokens']} tokens" if call.get("cached_tokens") else ""
                print(f"{call['timestamp']}  [{request_type}]  {call['model'] or '?'}  {call['elapsed_ms']:.0f} ms  {status}{cached}")
            for turn in records["turns"]:
                prompt = turn["user_message"].replace("\n", " ")[:100]
                print(f"{turn['timestamp']}  {turn['initiative']}  {prompt}")
            if history.vector_error:
                print(f"Memoria vectorial: {history.vector_error}")
            return 0
        if args.subcommand == "export":
            content = history.export_jsonl()
            if args.output:
                args.output.parent.mkdir(parents=True, exist_ok=True)
                descriptor = os.open(args.output, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
                try:
                    with os.fdopen(descriptor, "w", encoding="utf-8") as handle:
                        handle.write(content)
                    os.chmod(args.output, 0o600)
                except Exception:
                    try:
                        os.close(descriptor)
                    except OSError:
                        pass
                    raise
                print(f"Historial exportado a {args.output}")
            else:
                print(content, end="")
            return 0
        if not args.yes and input("¿Borrar llamadas, turnos y vectores locales? [s/N] ").strip().lower() not in {"s", "si", "sí", "y", "yes"}:
            print("Borrado cancelado.")
            return 0
        history.clear()
        print("Historial local borrado.")
        return 0
    if args.command == "index":
        if args.subcommand not in {"build", "status", "search"}:
            parser.error("usa `asn index build|status|search`")
        if args.test or args.test_mcp or args.auth:
            parser.error("`index` no se combina con pruebas ni autenticación")
        if args.subcommand == "search":
            from .project_search import IndexNotReady, search

            if not args.query:
                parser.error('usa `asn index search "texto"`')
            repo = args.repo.resolve() if args.repo else resolve_project_repo(Path.cwd())
            try:
                hits = search(repo, args.query, max(1, args.limit))
            except IndexNotReady as error:
                print(f"No se puede buscar: {error}.")
                return 1
            if not hits:
                print("Sin resultados.")
                return 0
            for number, hit in enumerate(hits, 1):
                print(f"{number}. {hit.path}  ›  {hit.heading}\n   {hit.snippet}")
            return 0
        if args.query:
            parser.error("el texto sólo es válido para `asn index search`")
        from .mcp import SpecNativeMcp
        from .project_index import build, index_path, is_current, mcp_export

        repo = args.repo.resolve() if args.repo else resolve_project_repo(Path.cwd())
        with SpecNativeMcp(repo, args.mcp_python, args.mcp_script) as mcp:
            export = mcp_export(mcp.call)
            if args.subcommand == "status":
                current, reason = is_current(repo, export)
                print(f"Índice del proyecto {index_path(repo).relative_to(repo)}: {reason}")
                return 0 if current else 1
            report = build(repo, export)
        print(f"Índice del proyecto reconstruido en {report.path.relative_to(repo)}")
        print("  " + ", ".join(f"{name}: {count}" for name, count in report.counts.items()))
        if report.dangling_dependencies:
            print(f"  Aviso: {report.dangling_dependencies} dependencia(s) apuntan a tareas que no existen.")
        for warning in report.warnings:
            print(f"  Aviso: {warning}")
        return 0
    if args.query:
        parser.error("el texto sólo es válido para `asn index search`")
    if args.subcommand is not None:
        parser.error("el subcomando sólo es válido para `asn secrets init`")
    if args.command == "setup":
        from .project_setup import setup_project

        repo = args.repo.resolve() if args.repo else Path.cwd()
        clients = {"codex", "claude", "opencode"} if args.clients == "all" else {args.clients}
        try:
            changed = setup_project(repo, clients)
        except (OSError, ValueError) as error:
            print(f"Error configurando ASN: {error}")
            return 2
        print(f"ASN configurado en {repo} para: {', '.join(sorted(clients))}.")
        if changed:
            print("Archivos creados o actualizados:")
            for path in changed:
                print(f"- {path.relative_to(repo)}")
        else:
            print("La configuración ya estaba actualizada.")
        return 0
    if (args.mcp_python is None) != (args.mcp_script is None):
        parser.error("--mcp-python y --mcp-script deben proporcionarse juntas")
    repo = args.repo.resolve() if args.repo else resolve_project_repo(Path.cwd())
    config = load_config(
        repo,
        args.config,
        args.question_mode,
        args.mcp_python,
        args.mcp_script,
        args.secrets_backend,
        args.secrets_file,
        args.gopass_file,
    )
    if args.test_embeddings:
        from .embedding_check import EmbeddingTestError, check_embeddings

        try:
            has_embedding_key_override = bool(config.embedding_api_key_env)
            embedding_key = os.getenv(config.embedding_api_key_env) if has_embedding_key_override else None
            resolved_embedding_credentials = None
            if (not has_embedding_key_override and embedding_key is None) or (config.embedding_api_base is None and config.api_base is None):
                try:
                    resolved_embedding_credentials = resolve_credentials(config)
                except SecretResolutionError:
                    resolved_embedding_credentials = None
            if not has_embedding_key_override:
                embedding_key = resolved_embedding_credentials.api_key if resolved_embedding_credentials else None
            embedding_base = config.embedding_api_base or (
                resolved_embedding_credentials.api_base if resolved_embedding_credentials else config.api_base
            )
            result = check_embeddings(
                api_key=embedding_key,
                model=config.embedding_model,
                base_url=embedding_base,
            )
            if config.history:
                from .history import HistoryStore

                HistoryStore(database_path(config.repo, "memory")).mark_embedding_profile_tested(
                    config.embedding_model or "", embedding_base
                )
        except (EmbeddingTestError, OSError, RuntimeError) as error:
            print(f"Falló la validación de embeddings: {error}")
            return 2
        print(f"Embeddings validados: modelo `{result.model}`, endpoint {result.endpoint}, dimensión {result.dimension}, duración {result.elapsed_ms:.0f} ms.")
        return 0
    try:
        credentials = resolve_credentials(config)
        missing = missing_credential_names(config, credentials)
        if missing:
            message = credential_setup_message(missing, config.api_key_env)
            record_failure("credentials", RuntimeError(message), model=config.model, endpoint=config.api_base)
            print(message)
            return 2
    except SecretResolutionError as error:
        record_failure("credentials", error, model=config.model, endpoint=config.api_base)
        print(f"No se pudieron resolver las credenciales ASN: {error}")
        print("Revisa el backend configurado o ejecuta `asn --auth` para configurarlo.")
        return 2
    if args.test:
        try:
            result = check_provider(
                credentials,
                reasoning_effort=effective_reasoning_effort(
                    config,
                    model=credentials.model,
                    api_base=credentials.api_base,
                ),
                on_request=lambda summary: print(summary),
            )
        except ProviderTestError as error:
            record_failure(
                "provider_test",
                error,
                model=credentials.model,
                endpoint=credentials.api_base,
                api_key=credentials.api_key,
            )
            print(f"Falló la validación del proveedor: {error}")
            return 2
        print(f"Proveedor validado: modelo `{result.model}`, HTTP {result.status_code}, respuesta: {result.response}")
        return 0
    if args.test_mcp:
        try:
            result = check_agent_mcp(config)
        except AgentMcpTestError as error:
            record_failure(
                "agent_mcp_test",
                error,
                model=credentials.model,
                endpoint=credentials.api_base,
                api_key=credentials.api_key,
                reasoning_effort=effective_reasoning_effort(
                    config,
                    model=credentials.model,
                    api_base=credentials.api_base,
                ),
                attempts=error.request_count,
            )
            print(f"Falló la prueba agente-MCP en etapa {error.stage}: {error}")
            print(f"Peticiones al modelo: {error.request_count}")
            if error.eval_log_path is not None:
                print(f"Eval temporal: {error.eval_log_path}")
            return 2
        except (OSError, RuntimeError, ValueError) as error:
            record_failure(
                "agent_mcp_test",
                error,
                model=credentials.model,
                endpoint=credentials.api_base,
                api_key=credentials.api_key,
                reasoning_effort=effective_reasoning_effort(
                    config,
                    model=credentials.model,
                    api_base=credentials.api_base,
                ),
            )
            print(f"Falló la prueba agente-MCP: {error}")
            return 2
        print("Prueba agente-MCP validada: el agente llamó a status y continuó tras recibir la respuesta.")
        print(f"Modelo: {result.model}")
        print(f"Peticiones al modelo: {result.request_count}; duración: {result.elapsed_ms:.0f} ms")
        if result.eval_log_path is not None:
            print(f"Eval temporal: {result.eval_log_path}")
        return 0
    if args.command == "models":
        try:
            result = list_provider_models(credentials)
        except ProviderModelListError as error:
            record_failure(
                "provider_models",
                error,
                model=credentials.model,
                endpoint=credentials.api_base,
                api_key=credentials.api_key,
            )
            print(f"No se pudo consultar el catálogo del proveedor: {error}")
            return 2
        print(f"GET {result.endpoint} — HTTP {result.status_code}")
        print(f"Modelo configurado: {result.model} ({'disponible' if result.configured_model_available else 'no aparece en el catálogo'})")
        print(f"Modelos disponibles ({len(result.model_ids)}):")
        for model_id in result.model_ids:
            print(f"- {model_id}")
        return 0 if result.configured_model_available else 2
    try:
        return Controller(config).run(args.initiative, preflight=args.preflight)
    except KeyboardInterrupt:
        print("\nSesión cancelada.")
        return 130
    except (OSError, RuntimeError, ValueError) as error:
        record_failure(
            "asn_cli",
            error,
            model=credentials.model,
            endpoint=credentials.api_base,
            api_key=credentials.api_key,
            reasoning_effort=effective_reasoning_effort(
                config,
                model=credentials.model,
                api_base=credentials.api_base,
            ),
            include_traceback=True,
        )
        print(f"Error del piloto: {error}")
        return 2


if __name__ == "__main__":
    raise SystemExit(main())


def asn_main() -> int:
    """Entry point público: ASN siempre valida el repositorio antes de iniciar."""
    return main(preflight_default=True)
