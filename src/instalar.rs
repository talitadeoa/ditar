//! Início no login, pelo mecanismo da Apple (`SMAppService.mainAppService`).
//!
//! Antes isto era um `.plist` de `launchd` escrito à mão em
//! `~/Library/LaunchAgents`. Três problemas: o caminho do binário tinha que
//! estar certo, o `launchctl bootstrap` podia falhar calado, e no fim o TCC
//! via um processo sem app — que não consegue pedir permissão nenhuma.
//!
//! Com `SMAppService` o macOS registra o **próprio app** como item de login:
//! um clique em Ajustes > Geral > Itens de Login, sem plist e sem
//! `launchctl`. Só funciona com bundle assinado (é o caso do `Ditar.app`).

use objc2_service_management::{SMAppService, SMAppServiceStatus};

fn servico() -> Option<objc2::rc::Retained<SMAppService>> {
    // `mainAppService` existe desde o macOS 13. Em versões anteriores o item
    // de login não é configurável por aqui; o app só abre quando o usuário
    // quiser (e o menu avisa isso).
    // Em macOS < 13 a classe não existe e `mainAppService` lançaria exceção.
    if objc2::runtime::AnyClass::get(c"SMAppService").is_none() {
        return None;
    }
    Some(unsafe { SMAppService::mainAppService() })
}

/// O app vai abrir no login?
pub fn inicio_no_login_ativo() -> bool {
    let Some(servico) = servico() else {
        return false;
    };
    let status = unsafe { servico.status() };
    status == SMAppServiceStatus::Enabled
}

/// `true` quando o usuário precisa aprovar em Ajustes > Itens de Login.
pub fn precisa_aprovacao() -> bool {
    let Some(servico) = servico() else {
        return false;
    };
    let status = unsafe { servico.status() };
    status == SMAppServiceStatus::RequiresApproval
}

/// Liga/desliga o início no login. Devolve o erro do sistema em texto.
pub fn definir_inicio_no_login(quer: bool) -> Result<(), String> {
    let Some(servico) = servico() else {
        return Err("início no login precisa do macOS 13 ou mais novo".to_string());
    };
    if quer {
        if inicio_no_login_ativo() {
            return Ok(());
        }
        if precisa_aprovacao() {
            // Já está registrado, só falta o usuário aprovar.
            unsafe { SMAppService::openSystemSettingsLoginItems() };
            return Ok(());
        }
        unsafe { servico.registerAndReturnError() }
            .map_err(|e| e.localizedDescription().to_string())
    } else {
        if !inicio_no_login_ativo() && !precisa_aprovacao() {
            return Ok(());
        }
        unsafe { servico.unregisterAndReturnError() }
            .map_err(|e| e.localizedDescription().to_string())
    }
}

/// Abre o painel de "Itens de Login" nos Ajustes.
pub fn abrir_itens_de_login() {
    unsafe { SMAppService::openSystemSettingsLoginItems() };
}
