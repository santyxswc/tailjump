/*
 * @file ptrace.rs
 * @brief The system call ptrace.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.6.0
 * @copyright Apache-2.0
 */

//! @brief The system call ptrace.

use super::{Answer, Context, SystemCall, unknown};
use crate::errno::Errno;

/// @brief The entry of the table.
pub const CALL: SystemCall = SystemCall {
    number: 101,
    support: "only `PTRACE_TRACEME`, which works once; the parent never does anything with it",
    run,
};

/// @brief `PTRACE_TRACEME`.
const TRACE_ME: u64 = 0;

/// @brief `ptrace(request, pid, addr, data)`.
///
/// A program that is traced stops at each signal and after `execve`, for its
/// parent. Here no signal is delivered and `execve` ends the run, so what is
/// left is the answer.
///
/// @param context What a system call receives.
///
/// @param arguments The request, and three more that this one does not use.
///
/// @return Zero, or that somebody traces it already.
fn run(context: &mut Context<'_>, arguments: &[u64; 6]) -> Answer {
    let [request, ..] = *arguments;
    if request != TRACE_ME {
        let call = context.effects.call;
        return unknown(context, call);
    }
    if context.process.traced {
        return Err(Errno::Eperm.into());
    }
    context.process.traced = true;
    Ok(0)
}
