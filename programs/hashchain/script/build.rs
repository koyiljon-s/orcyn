// Compiles both guest programs to RISC-V ELFs before the host builds.
use sp1_build::build_program_with_args;

fn main() {
    build_program_with_args("../chunk", Default::default());
    build_program_with_args("../aggregator", Default::default());
}
