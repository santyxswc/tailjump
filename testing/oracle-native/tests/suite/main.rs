/*
 * @file main.rs
 * @brief The processor of this machine passes the contract battery.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief The processor of this machine passes the contract battery.

#[test]
#[cfg_attr(
    not(all(target_os = "linux", target_arch = "x86_64")),
    ignore = "needs an x86-64 processor and Linux"
)]
fn the_contract_holds() {
    let mut native = oracle_native::create().expect("ptrace works");
    println!("{}", native.model());
    if let Err(wrong) = difftest::contract::check(native.as_mut()) {
        panic!("{}", wrong.join("\n"));
    }
}

#[test]
#[cfg(not(all(target_os = "linux", target_arch = "x86_64")))]
fn it_says_that_it_is_not_available() {
    assert!(oracle_native::create().is_err());
}
