/*
 * @file main.rs
 * @brief Unicorn passes the contract battery.
 * @author Santiago Caicedo
 * @date 2026-12-27
 * @since 0.3.0
 * @copyright Apache-2.0
 */

//! @brief Unicorn passes the contract battery.

#[test]
#[cfg(feature = "unicorn")]
fn the_contract_holds() {
    let mut unicorn = oracle_unicorn::create().expect("Unicorn starts");
    println!("{}", unicorn.model());
    if let Err(wrong) = difftest::contract::check(unicorn.as_mut()) {
        panic!("{}", wrong.join("\n"));
    }
}

#[test]
#[cfg(not(feature = "unicorn"))]
fn it_says_that_it_is_not_available() {
    assert!(oracle_unicorn::create().is_err());
}
