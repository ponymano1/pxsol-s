#![allow(unexpected_cfgs)]

use solana_program::sysvar::Sysvar;

solana_program::entrypoint!(process_instruction);

//程序入口函数
pub fn process_instruction(
    program_id: &solana_program::pubkey::Pubkey,            //程序id
    accounts: &[solana_program::account_info::AccountInfo], //所有账户信息
    data: &[u8],                                            //数据
) -> solana_program::entrypoint::ProgramResult {
    let accounts_iter = &mut accounts.iter(); //账户迭代器
                                              //获取用户账户
    let account_user = solana_program::account_info::next_account_info(accounts_iter)?;
    //获取数据账户
    let account_data = solana_program::account_info::next_account_info(accounts_iter)?;
    //获取系统账户
    let _ = solana_program::account_info::next_account_info(accounts_iter)?; // Program system
                                                                             //获取租金账户
    let _ = solana_program::account_info::next_account_info(accounts_iter)?; // Program sysvar rent

    //获取租金
    let rent_exemption = solana_program::rent::Rent::get()?.minimum_balance(data.len());

    // 这句的作用是根据用户账户的公钥（account_user.key）和当前程序的id（program_id），
    // 利用Solana提供的find_program_address函数，计算出一个程序衍生地址（Program Derived Address, PDA）
    // 这个PDA可以视为程序根据某些固定的种子（这里就是用户公钥的字节表示），唯一算出来的一个受程序控制的账户地址。
    // find_program_address函数返回一个元组：(pda, bump_seed)，其中pda是算出来的新地址，bump_seed是为防止与现有私钥有碰撞自动修正的因子。
    // 这样，任何用户都无法任意伪造账户来冒充PDA，确保程序安全性。一般常用于控制特定业务相关账户的访问和资产管理。
    let calculated_pda =
        solana_program::pubkey::Pubkey::find_program_address(&[&account_user.key.to_bytes()], program_id);
    //确保pda正确，防止用户使用其他账户的pda
    assert_eq!(account_data.key, &calculated_pda.0); // Ensure the PDA is correct.
                                                     //获取bumpseed                                                 //获取bump_seed
    let bump_seed = calculated_pda.1;

    // Data account is not initialized. Create an account and write data into it.
    //如果数据账户的lamports为0，说明还没有创建,则创建一个账户并写入数据

    // 这句的作用是判断数据账户（account_data）当前持有的 lamports（Solana上的原生代币）数量是否为 0。
    // try_borrow_lamports() 返回一个对 lamports 字段的可变引用，unwrap() 直接获取引用（如果借用失败会 panic）。
    // 解引用两次（**account_data...）获取 lamports 的具体数值。
    // 若等于 0，则表示这个账户还没有被创建或还没有资金，需要为其创建账户（即后续分配地址、资金和空间）。
    // 由于 account_data.try_borrow_lamports() 返回的是 Result<Ref<&mut u64>, _>，
    // unwrap() 后得到 Ref<&mut u64>，调用 * 解引用为 &mut u64，再解引用一次 * 得到 u64 的实际数值。
    // 因此需要两次解引用才能获得 lamports 的具体数值进行比较。
    if **account_data.try_borrow_lamports().unwrap() == 0 {
        //创建账户
        // 这句的作用是调用 Solana 系统指令中的 create_account 函数，在账户系统中为数据账户（account_data）创建一个新的账户。
        // 参数包括：
        // - account_user.key：创建账户的发起者（用户）的公钥。
        // - account_data.key：新创建账户的公钥（数据账户的地址）。
        // - rent_exemption：账户需要支付的最小租金金额。
        // - data.len() as u64：账户需要分配的空间大小（以字节为单位）。
        // - program_id：程序的公钥，用于标识账户所属的程序。
        // invoke_signed 函数会执行创建账户的操作，并使用指定的账户作为签名者（&[&[&account_user.key.to_bytes(), &[bump_seed]]]）。
        // 这样确保只有用户账户有权限创建和控制这个数据账户。
        solana_program::program::invoke_signed(
            &solana_program::system_instruction::create_account(
                account_user.key,
                account_data.key,
                rent_exemption,
                data.len() as u64,
                program_id,
            ),
            accounts,
            &[&[&account_user.key.to_bytes(), &[bump_seed]]],
        )?;
        //将数据写入数据账户
        account_data.data.borrow_mut().copy_from_slice(data);
        return Ok(());
    }

    //如果数据账户的lamports小于租金，则需要充值
    if rent_exemption > account_data.lamports() {
        //充值
        // 这句的作用是调用 Solana 系统指令中的 transfer 函数，将用户账户（account_user）的 lamports 转移到数据账户（account_data）。
        // 参数包括：
        // - account_user.key：转账的发起者（用户）的公钥。
        // - account_data.key：转账的目标账户（数据账户）的公钥。
        // - rent_exemption - account_data.lamports()：转账的金额（需要支付的租金减去当前账户的租金）。
        // invoke 函数会执行转账的操作，并使用指定的账户作为签名者（accounts）。
        // 这样确保只有用户账户有权限转账到数据账户。
        solana_program::program::invoke(
            &solana_program::system_instruction::transfer(
                account_user.key,
                account_data.key,
                rent_exemption - account_data.lamports(),
            ),
            accounts,
        )?;
    }

    //如果数据账户的lamports大于租金，则需要退回多余的资金
    // 这句的作用是判断数据账户（account_data）当前持有的 lamports（Solana上的原生代币）数量是否大于需要支付的租金（rent_exemption）。
    // 若大于，则将多余的资金退回给用户账户（account_user）。
    // lamports.borrow_mut() 返回一个对 lamports 字段的可变引用，borrow_mut() 直接获取引用（如果借用失败会 panic）。
    // 解引用两次（**account_user.lamports...）获取 lamports 的具体数值。
    // 解引用两次（**account_data.lamports...）获取 lamports 的具体数值。
    // 若大于，则将多余的资金退回给用户账户（account_user）。
    // 由于 account_user.lamports.borrow_mut() 返回的是 Result<Ref<&mut u64>, _>，
    // unwrap() 后得到 Ref<&mut u64>，调用 * 解引用为 &mut u64，再解引用一次 * 得到 u64 的实际数值。
    if rent_exemption < account_data.lamports() {
        **account_user.lamports.borrow_mut() = account_user.lamports() + account_data.lamports() - rent_exemption;
        **account_data.lamports.borrow_mut() = rent_exemption;
    }

    //重新分配空间
    // 这句的作用是重新分配数据账户（account_data）的空间大小，使其能够容纳新的数据（data.len()）。
    // resize(data.len()) 会根据新的需求调整账户的存储空间，如果需要扩大，会分配新的内存，并复制旧数据；如果需要缩小，会释放多余的内存。
    // 这样确保数据账户有足够的空间来存储新的数据，同时避免浪费资源。
    account_data.resize(data.len())?;
    // Overwrite old data with new data.
    account_data.data.borrow_mut().copy_from_slice(data);

    Ok(())
}
